//! [`Network`] → vizshape [`Geometry`]：布局、combo 框、边路径、标签。
//!
//! 布局总在像素空间做（G6 的选项都是 px）；输出单位由 [`Units`] 决定：GUI 1:1，字符格按
//! [`CellScale`] 把像素换成列 / 行。字符格里节点至少 3×2 格，标签在框里（`center`）时框长到放得下
//! 文字——这些放大后的尺寸先换回像素再布局，所以间距按放大后的框算，不会挤在一起。

use super::edge::{self, EdgePath, flatten, point_at};
use super::frame::{self, Boxes};
use super::label::{around, on_edge, turn_about, turned_bounds, upright};
use super::port::CellPort;
use super::shape::clip;
use super::{ComboShape, EdgeKind, End, LabelTurn, NetLabel, NetLayout, Network, Placement};
use crate::diag::Error;
use crate::text::Wrap;
use graphlayout::{Cluster, Edge as LEdge, Graph, Layout, Node as LNode, Positions};
use vizshape::geom::{
    Align, Curve, Font, FontSize, Geometry, LineKind, Marker, Point, Prim, Rect, Role, ShapeKind,
    Stroke, Symbol,
};
use vizshape::metrics::Metrics;
use vizshape::text::Label;

/// 字符格换算：一列、一行各相当于多少像素。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellScale {
    /// 每列的像素。
    pub px_per_col: f64,
    /// 每行的像素。
    pub px_per_row: f64,
}

/// 终端依次尝试的换算档（越往后越紧凑），与 `TermDiagram` 的档数一致：每列 8px 起，行高是列宽的两倍
/// （字符格大约 1:2）。
pub const CELL_SCALES: [CellScale; 5] = [
    CellScale {
        px_per_col: 8.0,
        px_per_row: 16.0,
    },
    CellScale {
        px_per_col: 10.0,
        px_per_row: 20.0,
    },
    CellScale {
        px_per_col: 12.0,
        px_per_row: 24.0,
    },
    CellScale {
        px_per_col: 14.0,
        px_per_row: 28.0,
    },
    CellScale {
        px_per_col: 16.0,
        px_per_row: 32.0,
    },
];

/// 图的最大边长（px）：超过时布局报错（不可信输入里的极端坐标）。
const MAX_EXTENT: f64 = 1.0e6;

/// 像素 → 输出单位。
#[derive(Debug, Clone, Copy)]
pub(super) struct Units {
    /// 字符格输出（坐标取整、框线画在外接矩形上）。
    pub(super) cells: bool,
    /// 横向比例。
    pub(super) sx: f64,
    /// 纵向比例。
    pub(super) sy: f64,
}

impl Units {
    /// 像素点 → 输出单位。示例：字符格 8px/列、16px/行，`(80, 32)` -> `(10, 2)`。
    fn pt(&self, p: Point) -> Point {
        Point::new(p.x * self.sx, p.y * self.sy)
    }
    /// 字符格时取整到格子边界。位置按 `floor(v + 0.5)` 取整：整格平移后结果也只平移（`round` 在负半轴的
    /// `.5` 上方向相反），去重叠按整格平移的框才与画出来的一致。
    ///
    /// 示例：`(1.4, 2.6, 3.2, 1.0)` -> `(1, 3, 3, 1)`；`(-0.5, 0.5, 1, 1)` -> `(0, 1, 1, 1)`。
    pub(super) fn snap(&self, r: Rect) -> Rect {
        if self.cells {
            Rect::new(
                (r.x + 0.5).floor(),
                (r.y + 0.5).floor(),
                r.w.round().max(1.0),
                r.h.round().max(1.0),
            )
        } else {
            r
        }
    }
}

/// 一个标签的测量结果。
pub(super) struct Measured {
    /// 文字。
    pub(super) label: Label,
    /// 字体。
    pub(super) font: Font,
    /// 尺寸（输出单位）。
    pub(super) size: (f64, f64),
}

/// 测量标签（输出单位）；空文字返回 `None`。示例：`"node-1"`、字符格 -> 6×1。
pub(super) fn measure(l: &NetLabel, metrics: &dyn Metrics, u: Units) -> Option<Measured> {
    let mut label = Label::plain(&l.text);
    if label.is_empty() {
        return None;
    }
    let font = if u.cells {
        Font::regular(FontSize::CELL)
    } else {
        Font {
            size: FontSize::px(l.font_size.clamp(4.0, 96.0)),
            bold: l.bold,
        }
    };
    if let Some(w) = l.wrap.filter(|w| w.is_finite() && *w > 0.0) {
        let max = (w * u.sx).max(if u.cells { 4.0 } else { 20.0 });
        label = label.wrapped(max, &|s| metrics.text_width(s, font));
    }
    let s = metrics.label_size(&label, font);
    Some(Measured {
        label,
        font,
        size: (s.w.ceil(), s.h.ceil()),
    })
}

/// GUI 布局：1 单位 = 1px。
///
/// 示例：两个节点一条边、网格布局 -> 两个圆、一条直线（端点在圆周上）、两个节点下方的标签。
pub fn layout(net: &Network, metrics: &dyn Metrics) -> Result<Geometry, Error> {
    build(net, metrics, GUI, None)
}

/// GUI 单位（1:1 像素）。
const GUI: Units = Units {
    cells: false,
    sx: 1.0,
    sy: 1.0,
};

/// 字符格布局：按 `scale` 把像素换成列 / 行，`metrics` 是字符格度量。
///
/// 示例：`layout_cells(&net, &CellMetrics, CELL_SCALES[0])` -> 64px 的节点是 8×4 格，32px 的是一个字符。
pub fn layout_cells(
    net: &Network,
    metrics: &dyn Metrics,
    scale: CellScale,
) -> Result<Geometry, Error> {
    build(net, metrics, cell_units(scale), None)
}

/// 同 [`layout_cells`]，但复用 [`place`] 算好的像素布局（不重跑布局）：只按这一档的字符格节点框
/// 去重叠（子图由内向外，间距一格）。终端依次试各档换算时，迭代式布局（力导向等）只跑一次。
///
/// 示例：`let p = place(&net)?; layout_cells_placed(&net, &CellMetrics, CELL_SCALES[2], &p)` -> 与
/// `layout_cells` 同样的几何结构，节点位置来自 `p`。
pub fn layout_cells_placed(
    net: &Network,
    metrics: &dyn Metrics,
    scale: CellScale,
    placed: &Positions,
) -> Result<Geometry, Error> {
    build(net, metrics, cell_units(scale), Some(placed))
}

/// 像素布局（GUI 的节点尺寸），给 [`layout_cells_placed`] 复用。示例：两个节点、网格 -> 两个节点框。
pub fn place(net: &Network) -> Result<Positions, Error> {
    let node_px: Vec<(f64, f64)> = net.nodes.iter().map(|n| px_size(n.size)).collect();
    run_layout(net, &layout_graph(net, &node_px))
}

/// 换算档 → 输出单位。示例：每列 8px、每行 16px -> `sx = 1/8`、`sy = 1/16`。
fn cell_units(scale: CellScale) -> Units {
    let pos = |v: f64, d: f64| if v.is_finite() && v > 0.0 { v } else { d };
    Units {
        cells: true,
        sx: 1.0 / pos(scale.px_per_col, 8.0),
        sy: 1.0 / pos(scale.px_per_row, 16.0),
    }
}

/// 节点的像素尺寸（非有限当 0，限在 1..=1000）。示例：`(32, 32)` -> `(32, 32)`；`(NaN, 5000)` -> `(1, 1000)`。
fn px_size(size: (f64, f64)) -> (f64, f64) {
    let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
    (
        fin(size.0).clamp(1.0, 1_000.0),
        fin(size.1).clamp(1.0, 1_000.0),
    )
}

/// 字符格里画成一个字符的小节点的边长上限（px）：画成框也只有 4×2 格，是个碎框，中心又落不到格子中线上，水平的线接歪。
const DOT_PX: f64 = 32.0;

/// 小到只画一个字符的节点（字符格）：没有框里的文字、图标，也没有连接桩。
///
/// 示例：32px 的圆（G6 默认大小）、标签在下边 -> true（画 `●`）；同样大小、标签在正中，或 40px 的圆 -> false。
fn is_dot(n: &super::NetNode, (w, h): (f64, f64)) -> bool {
    w.max(h) <= DOT_PX
        && n.icon.is_none()
        && n.ports.is_empty()
        && n.label
            .as_ref()
            .is_none_or(|l| l.placement != Placement::Center)
}

/// 布局用的图：节点尺寸（加 antv-dagre 的间距）、两端都是节点的边、子图与内边距。
///
/// 示例：两个 32px 的节点、一条边、网格 -> 两个 32×32 的节点、一条边。
fn layout_graph(net: &Network, node_px: &[(f64, f64)]) -> Graph {
    let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
    let pad_max = |p: &[f64; 4]| p.iter().copied().map(fin).fold(0.0, f64::max);
    // antv-dagre 的节点间距算在节点尺寸里（见 [`NetLayout::Dagre::node_pad`]）。
    let (pad_x, pad_y) = match net.layout {
        NetLayout::Dagre { node_pad, .. } => (
            fin(node_pad.0).clamp(0.0, 1e4),
            fin(node_pad.1).clamp(0.0, 1e4),
        ),
        _ => (0.0, 0.0),
    };
    Graph {
        nodes: net
            .nodes
            .iter()
            .zip(node_px)
            .map(|(n, &(w, h))| LNode {
                width: w + 2.0 * pad_x,
                height: h + 2.0 * pad_y,
                cluster: n.combo.filter(|&c| c < net.combos.len()),
            })
            .collect(),
        edges: net
            .edges
            .iter()
            .filter_map(|e| match (e.source, e.target) {
                (End::Node(s), End::Node(t)) if s < net.nodes.len() && t < net.nodes.len() => {
                    Some(LEdge::new(s, t))
                }
                _ => None,
            })
            .collect(),
        clusters: net
            .combos
            .iter()
            .map(|c| Cluster {
                parent: c.parent.filter(|&p| p < net.combos.len()),
                padding: pad_max(&c.padding),
            })
            .collect(),
    }
}

/// 按画出来的框去重叠（[`Boxes`]：节点框 ∪ 标签，combo 的框线、内边距与标签），子图由内向外。迭代式布局
/// 只按节点尺寸排，而 combo 画出来要包住成员的标签、字符格里的框也比像素大：不再推一次，combo 会压住旁边的。
/// 在输出单位里推：字符格先把节点框的左上角对齐到格子，间距与每次平移都是整格（一列、一行），推开时用的框与
/// 画出来的逐格一致（嵌套多深都不累加误差）；GUI 间距 0、不取整。
///
/// 示例：两个仓库 combo 各含两层子 combo，字符格里画出来的框比像素布局大、互相压住 -> 被推开，框之间不相交。
fn settle(graph: &Graph, placed: &Positions, boxes: &Boxes<'_>, u: Units) -> Positions {
    let mut centers: Vec<graphlayout::Point> = placed
        .nodes
        .iter()
        .map(|r| graphlayout::Point::new(r.center().x * u.sx, r.center().y * u.sy))
        .collect();
    centers.resize(graph.nodes.len(), graphlayout::Point::default());
    let (gap, step) = if u.cells {
        // 节点框的尺寸已是整格：左上角对齐到格子后只做整格平移，取整的结果只跟着平移。
        for (c, &(w, h)) in centers.iter_mut().zip(boxes.sizes) {
            c.x = (c.x - w / 2.0 + 0.5).floor() + w / 2.0;
            c.y = (c.y - h / 2.0 + 0.5).floor() + h / 2.0;
        }
        ((1.0, 1.0), Some((1.0, 1.0)))
    } else {
        ((0.0, 0.0), None)
    };
    graphlayout::overlap::separate_nested_by(graph, &mut centers, boxes, gap, step);
    let px: Vec<graphlayout::Point> = centers
        .iter()
        .map(|c| graphlayout::Point::new(c.x / u.sx, c.y / u.sy))
        .collect();
    let mut p = graphlayout::place::from_centers(graph, &px);
    // `from_centers` 把整体平移到 `(0, 0)` 起：字符格里把平移量取整到格子，节点框仍在格子上。
    if let (true, Some(r), Some(c)) = (u.cells, p.nodes.first(), px.first()) {
        let (dx, dy) = ((r.center().x - c.x) * u.sx, (r.center().y - c.y) * u.sy);
        let (fx, fy) = ((dx.round() - dx) / u.sx, (dy.round() - dy) / u.sy);
        for r in p.nodes.iter_mut().chain(p.clusters.iter_mut()) {
            r.x += fx;
            r.y += fy;
        }
        for q in p.edges.iter_mut().flatten() {
            q.x += fx;
            q.y += fy;
        }
    }
    p
}

/// 布局主流程；`placed` 给出时复用它的节点中心（只按本档的节点框去重叠）。示例：见 [`layout`]。
fn build(
    net: &Network,
    metrics: &dyn Metrics,
    u: Units,
    placed: Option<&Positions>,
) -> Result<Geometry, Error> {
    let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
    // 1. 标签与节点的有效尺寸（像素）。
    let node_labels: Vec<Option<Measured>> = net
        .nodes
        .iter()
        .map(|n| n.label.as_ref().and_then(|l| measure(l, metrics, u)))
        .collect();
    let node_px: Vec<(f64, f64)> = net
        .nodes
        .iter()
        .zip(&node_labels)
        .map(|(n, lab)| {
            let (w, h) = px_size(n.size);
            if !u.cells {
                return (w, h);
            }
            // 字符格：至少 3×2 格；标签在框里时框放得下文字（左右各一格边框）。
            let mut cw = (w * u.sx).round().max(3.0);
            let mut ch = (h * u.sy).round().max(2.0);
            if let (Some(m), Some(Placement::Center)) = (lab, n.label.as_ref().map(|l| l.placement))
            {
                cw = cw.max(m.size.0 + 2.0);
                ch = ch.max(m.size.1 + 2.0);
            }
            // 同一条边上的桩各占一格，再加两个角。
            let (pw, ph) = super::port::cell_room(&n.ports);
            (cw, ch) = (cw.max(pw), ch.max(ph));
            (cw / u.sx, ch / u.sy)
        })
        .collect();

    // 2. 布局（像素）：复用给定的像素布局时只按本档的框去重叠。
    let graph = layout_graph(net, &node_px);
    // 去重叠用的度量：与第 3、4 步画框用同一套函数（节点框 ∪ 标签、combo 的框线 / 内边距 / 标签）。
    let combo_labels: Vec<Option<Measured>> = net
        .combos
        .iter()
        .map(|c| c.label.as_ref().and_then(|l| measure(l, metrics, u)))
        .collect();
    // 画成一个字符的节点只在这里变小：布局仍按原来的大小排，间距不跟着缩。
    let node_units: Vec<(f64, f64)> = net
        .nodes
        .iter()
        .zip(&node_px)
        .map(|(n, &(w, h))| match u.cells && is_dot(n, px_size(n.size)) {
            true => (1.0, 1.0),
            false => (w * u.sx, h * u.sy),
        })
        .collect();
    let boxes = Boxes {
        net,
        sizes: &node_units,
        node_labels: &node_labels,
        combo_labels: &combo_labels,
        u,
    };
    let laid = match placed {
        Some(p) => settle(&graph, p, &boxes, u),
        // 树布局族在字符格里按"节点框 + 框外标签"重排（盒子至少这么大、间距至少两列 / 一行）：G6 的盒子
        // 是像素尺寸（如 getWidth 32），字符格的框与标签大得多，按原尺寸排会叠在一起。
        None if u.cells && net.layout.is_tree() => {
            let mut g = graph.clone();
            for ((n, m), nd) in g.nodes.iter_mut().zip(&node_labels).zip(&net.nodes) {
                let Some(m) = m else { continue };
                let (lw, lh) = (m.size.0 / u.sx, m.size.1 / u.sy);
                // 标签在框外的哪一侧就把框往两侧对称地加宽 / 加高（布局按中心对齐，对称才不偏）。
                let (sx, sy) = match nd.label.as_ref().map(|l| l.placement) {
                    Some(Placement::Left | Placement::Right) => (true, false),
                    Some(Placement::Top | Placement::Bottom) => (false, true),
                    Some(
                        Placement::TopLeft
                        | Placement::TopRight
                        | Placement::BottomLeft
                        | Placement::BottomRight,
                    ) => (true, true),
                    _ => (false, false),
                };
                if sx {
                    n.width += 2.0 * lw;
                }
                if sy {
                    n.height += 2.0 * lh;
                    n.width = n.width.max(lw);
                }
            }
            let gap = (2.0 / u.sx).max(1.0 / u.sy);
            run(&net.layout.with_fit(gap), net, &g)?
        }
        None => {
            let p = run_layout(net, &graph)?;
            if net.layout.is_iterative() && !net.combos.is_empty() {
                settle(&graph, &p, &boxes, u)
            } else {
                p
            }
        }
    };
    // 预设坐标的平移量：数据里的控制点与节点坐标在同一坐标系，跟着平移。
    let preset_shift = match (&net.layout, net.nodes.first(), laid.nodes.first()) {
        (NetLayout::Preset, Some(n), Some(r)) => {
            let (x, y) = n.position.unwrap_or((0.0, 0.0));
            Some((r.center().x - fin(x), r.center().y - fin(y)))
        }
        _ => None,
    };

    // 3. 节点框（输出单位）与像素空间的几何（边路径用）。
    let centers_px: Vec<Point> = laid
        .nodes
        .iter()
        .map(|r| Point::new(r.center().x, r.center().y))
        .collect();
    let node_rects: Vec<Rect> = centers_px
        .iter()
        .zip(&node_units)
        .map(|(c, &size)| frame::node_rect(u.pt(*c), size, u))
        .collect();
    let node_px_rects: Vec<Rect> = centers_px
        .iter()
        .zip(&node_px)
        .map(|(c, &(w, h))| Rect::new(c.x - w / 2.0, c.y - h / 2.0, w, h))
        .collect();
    let offset = |l: &NetLabel| frame::offset(l, u);
    let node_label_rects: Vec<Option<Rect>> = net
        .nodes
        .iter()
        .zip(&node_labels)
        .zip(&node_rects)
        .map(|((n, m), r)| Some(frame::label_rect(*r, n.label.as_ref()?, m.as_ref()?, u)))
        .collect();
    // 第一个根节点（没有入边的节点，G6 `getRootsData()[0]`）与有出边的节点：径向边、径向标签用。
    let (root, has_out) = {
        let n = net.nodes.len();
        let (mut has_in, mut has_out) = (vec![false; n], vec![false; n]);
        for e in &net.edges {
            if let (End::Node(s), End::Node(t)) = (e.source, e.target)
                && s != t
                && t < n
            {
                has_in[t] = true;
                if s < n {
                    has_out[s] = true;
                }
            }
        }
        let root = (0..n).find(|&i| !has_in[i]).or((n > 0).then_some(0));
        (root, has_out)
    };
    // 转过的节点标签（只在 GUI）：框（水平、中心已就位）与转角。
    let node_label_turned: Vec<Option<(Rect, f64)>> = net
        .nodes
        .iter()
        .enumerate()
        .zip(&node_labels)
        .map(|((i, n), m)| {
            let (l, m, r) = (n.label.as_ref()?, m.as_ref()?, node_label_rects[i]?);
            let radial_root = root
                .filter(|&k| k != i)
                .map(|k| (node_rects[k].center(), !has_out[i]));
            Some(frame::turned(l, m, r, node_rects[i], radial_root, u))
        })
        .collect();

    // 轮廓（hull 插件）在所有元素下面。
    // 成员的范围按"节点框 ∪ 标签"算（G6 按元素的渲染框，含标签）。
    let member_rects: Vec<Rect> = node_rects
        .iter()
        .zip(&node_label_turned)
        .map(|(r, l)| match l {
            Some((l, a)) => r.union(&turned_bounds(*l, *a)),
            None => *r,
        })
        .collect();
    let mut prims: Vec<Prim> =
        super::plugins::hull_prims(&net.plugins, &node_rects, &member_rects, metrics, u);
    let mut texts: Vec<Prim> = Vec::new();

    // 4. combo：由内向外按成员（节点框、节点标签、子 combo 框与其标签）求框。
    let nc = net.combos.len();
    let depth: Vec<usize> = (0..nc)
        .map(|c| {
            let (mut d, mut p) = (0, net.combos[c].parent);
            while let Some(q) = p.filter(|&q| q < nc) {
                d += 1;
                p = net.combos[q].parent;
                if d > nc {
                    break;
                }
            }
            d
        })
        .collect();
    let mut content: Vec<Option<Rect>> = vec![None; nc];
    let grow = |content: &mut Vec<Option<Rect>>, c: usize, r: Rect| {
        content[c] = Some(content[c].map_or(r, |b| b.union(&r)));
    };
    for (i, n) in net.nodes.iter().enumerate() {
        if let Some(c) = n.combo.filter(|&c| c < nc) {
            grow(&mut content, c, node_rects[i]);
            if let Some((l, a)) = node_label_turned[i] {
                grow(&mut content, c, turned_bounds(l, a));
            }
        }
    }
    let mut order: Vec<usize> = (0..nc).collect();
    order.sort_by_key(|&c| std::cmp::Reverse(depth[c]));
    let mut combo_rects: Vec<Option<Rect>> = vec![None; nc];
    let mut combo_prims: Vec<(usize, Prim)> = Vec::new();
    for c in order {
        let Some(inner) = content[c] else { continue };
        let combo = &net.combos[c];
        let measured = combo_labels[c].as_ref();
        let f = frame::combo_frame(combo, inner, measured, u);
        combo_rects[c] = Some(f.rect);
        if let (Some(l), Some(m), Some(lr)) = (&combo.label, measured, f.label) {
            texts.push(Prim::Text {
                rect: lr,
                label: m.label.clone(),
                align: Align::Center,
                font: m.font,
                color: l.color,
                background: l.background,
                angle: 0.0,
                role: Role::Cluster(c),
            });
        }
        if let Some(p) = combo.parent.filter(|&p| p < nc) {
            grow(&mut content, p, f.outer);
        }
        combo_prims.push((
            depth[c],
            Prim::Shape {
                rect: f.rect,
                kind: f.kind,
                paint: combo.paint,
                role: Role::Cluster(c),
            },
        ));
    }
    // 外层先画。
    combo_prims.sort_by_key(|(d, _)| *d);
    prims.extend(combo_prims.into_iter().map(|(_, p)| p));

    // 5. 边：像素空间算路径，再换单位。
    let mut edge_curves = Vec::new();
    // 布局给出拐点的边：dagre（`controlPoints: true`）与鱼骨图（G6 把拐点写进边的 controlPoints）。
    let dagre_points = matches!(
        net.layout,
        NetLayout::Dagre {
            control_points: true,
            ..
        } | NetLayout::Fishbone(_)
    );
    // 一端的像素几何（框与形状）与字符格裁剪框：节点用自己的框，combo 用它画出来的框（圆 combo 在 GUI 里
    // 按圆裁）；连接桩换成桩所在的小圆（简单桩是一个点）。
    let end_px = |end: End| -> Option<(Rect, Symbol)> {
        match end {
            End::Node(n) => Some((*node_px_rects.get(n)?, net.nodes[n].shape)),
            End::Combo(c) => {
                let r = (*combo_rects.get(c)?)?;
                let shape = match (net.combos[c].shape, u.cells) {
                    (ComboShape::Circle, false) => Symbol::Circle,
                    _ => Symbol::Rect,
                };
                Some((
                    Rect::new(r.x / u.sx, r.y / u.sy, r.w / u.sx, r.h / u.sy),
                    shape,
                ))
            }
        }
    };
    // 一端画出来的框与（节点的）标签框（输出单位）。
    let end_box = |end: End| -> Option<EndBox> {
        match end {
            End::Node(n) => Some((*node_rects.get(n)?, node_label_rects[n])),
            End::Combo(c) => Some((combo_rects.get(c).copied().flatten()?, None)),
        }
    };
    // 字符格里边标签要让开的节点框：没有填色的框是透的（G6 里线和文字从里面透出来），不用让。
    let opaque: Vec<Rect> = net
        .nodes
        .iter()
        .zip(&node_rects)
        .filter(|(n, _)| !n.paint.no_fill)
        .map(|(_, r)| *r)
        .collect();
    // `cubic-radial` 的圆心：第一个根节点（没有入边的节点，G6 `getRootsData()[0]`），像素空间。
    let origin = root.and_then(|i| node_px_rects.get(i)).map(|r| r.center());
    // 字符格里按正交路由画的边：树布局的折线（G6 里是直线或 orth），缩进树的所有边（G6 示例都是 orth 折线
    // 或自定义的折线边；斜线会穿过右侧的标签列）。
    let tree_orth = matches!(net.layout, NetLayout::Tree(_));
    let indented = matches!(
        &net.layout,
        NetLayout::Tree(t) if matches!(t.kind, graphlayout::TreeKind::Indented { .. })
    );
    // 字符格里各节点的桩（矢量后端为空）。
    let cell_ports: Vec<Vec<CellPort>> = net
        .nodes
        .iter()
        .zip(&node_rects)
        .map(|(n, r)| match u.cells {
            true => super::port::cells(*r, &n.ports),
            false => Vec::new(),
        })
        .collect();
    let mut li = 0usize;
    for (i, e) in net.edges.iter().enumerate() {
        let (Some(sgeom), Some(tgeom), Some(sbox), Some(tbox)) = (
            end_px(e.source),
            end_px(e.target),
            end_box(e.source),
            end_box(e.target),
        ) else {
            continue;
        };
        // 只有两端都是节点的边进了布局图（与 `layout_graph` 的过滤一致）。
        let laid_edge = if matches!((e.source, e.target), (End::Node(_), End::Node(_))) {
            li += 1;
            laid.edges.get(li - 1)
        } else {
            None
        };
        let ctrl: Vec<Point> = if dagre_points {
            laid_edge
                .filter(|p| p.len() > 2)
                .map(|p| {
                    p[1..p.len() - 1]
                        .iter()
                        .map(|q| Point::new(q.x, q.y))
                        .collect()
                })
                .unwrap_or_default()
        } else if let Some((dx, dy)) = preset_shift {
            e.control_points
                .iter()
                .map(|&(x, y)| Point::new(fin(x) + dx, fin(y) + dy))
                .collect()
        } else {
            Vec::new()
        };
        // 两端的连接桩：矢量后端端点落在桩的圆上；字符格里接在边框上桩的那一格。自环不用桩：环要绕着节点画。
        let picked = |end, port, rect, other, other_rect| {
            let k = super::port::pick(&net.nodes, end, port, rect, other, other_rect)?;
            let End::Node(n) = end else { return None };
            cell_ports[n].get(k).copied()
        };
        let (sport, tport) = if u.cells && e.source != e.target {
            (
                picked(e.source, e.source_port, sgeom.0, e.target, tgeom.0),
                picked(e.target, e.target_port, tgeom.0, e.source, sgeom.0),
            )
        } else {
            (None, None)
        };
        // 字符格里的正交边（`router: orth`、树布局的折线、缩进树的所有边）：在字符格里路由，横竖段落在格子中线上，
        // 终端画成框线而不是盲文斜线（见 [`cell_orth`]）。
        let cell_route = if u.cells && e.source != e.target {
            let pad = match e.kind {
                EdgeKind::Polyline { orth: Some(p), .. } => Some(p),
                EdgeKind::Polyline { .. } if tree_orth => Some([10.0; 4]),
                _ if indented => Some([10.0; 4]),
                _ => None,
            };
            let bends: Vec<Point> = ctrl.iter().map(|p| u.pt(*p)).collect();
            match pad {
                Some(pad) => {
                    let pad = [pad[0] * u.sy, pad[1] * u.sx, pad[2] * u.sy, pad[3] * u.sx];
                    cell_orth(sbox, tbox, (sport, tport), &bends, pad)
                }
                // 直线、折线本来就横平竖直时也画成框线。
                None if matches!(e.kind, EdgeKind::Line | EdgeKind::Polyline { .. }) => {
                    let end = |port: Option<CellPort>, px: Rect| {
                        port.map_or(u.pt(px.center()), |p| p.cell)
                    };
                    let mut points = vec![end(sport, sgeom.0)];
                    points.extend(bends);
                    points.push(end(tport, tgeom.0));
                    cell_straight(sbox, tbox, points)
                }
                None => None,
            }
        } else {
            None
        };
        let (sgeom0, tgeom0) = (sgeom, tgeom);
        let (sgeom, tgeom) = if u.cells || e.source == e.target {
            (sgeom, tgeom)
        } else {
            let sp = super::port::geom(
                &net.nodes,
                e.source,
                e.source_port,
                sgeom.0,
                e.target,
                tgeom.0,
            );
            let tp = super::port::geom(
                &net.nodes,
                e.target,
                e.target_port,
                tgeom.0,
                e.source,
                sgeom.0,
            );
            (sp.unwrap_or(sgeom), tp.unwrap_or(tgeom))
        };
        // G6 `router: orth`：从两端的连接点（节点中心或桩）出发、绕开两端节点框（加留白）的正交拐点，
        // 路由经过数据里的控制点；端点再按普通折线裁到轮廓上（G6 `Polyline.getControlPoints`）。
        let ctrl = match e.kind {
            EdgeKind::Polyline {
                orth: Some(pad), ..
            } if !u.cells && e.source != e.target => super::orth::orth(
                sgeom.0.center(),
                tgeom.0.center(),
                sgeom0.0,
                tgeom0.0,
                &ctrl,
                pad,
            ),
            _ => ctrl,
        };
        let path = edge::route(e, sgeom, tgeom, &ctrl, origin);
        let (points, curve) = match cell_route {
            Some(points) => (points, Curve::Linear),
            None => to_units(&path, u, (sbox, sport), (tbox, tport)),
        };
        if points.len() < 2 {
            continue;
        }
        if curve != Curve::Linear {
            edge_curves.push((i, curve));
        }
        if let Some(l) = &e.label
            && let Some(m) = measure(l, metrics, u)
        {
            let ratio = match l.placement {
                Placement::Ratio(r) => r,
                _ => 0.5,
            };
            let along = if curve == Curve::Bezier {
                flatten(
                    &EdgePath {
                        points: points.clone(),
                        curve,
                    },
                    12,
                )
            } else {
                points.clone()
            };
            let (at, dir) = point_at(&along, ratio);
            // 沿边转（G6 `labelAutoRotate: true`；只在 GUI）：偏移量也沿转过的坐标轴（G6 `getXYByPlacement`）。
            let spot = match l.turn {
                // 字符格：标签占整行文字，压在节点上会把节点盖住，沿边挪到不压节点框的位置。
                _ if u.cells => {
                    cell_edge_label(&along, ratio, m.size, &opaque, u).map(|r| (r, 0.0))
                }
                LabelTurn::AlongEdge => {
                    let a = upright(dir.0, dir.1);
                    let r = on_edge(at, m.size, (0.0, 0.0));
                    Some((turn_about(r, r.center(), a, offset(l)), a))
                }
                _ => Some((on_edge(at, m.size, offset(l)), 0.0)),
            };
            if let Some((rect, angle)) = spot {
                texts.push(Prim::Text {
                    rect,
                    label: m.label,
                    align: Align::Center,
                    font: m.font,
                    color: l.color,
                    // 有意偏离：G6 默认不铺底色（标签被线穿过）；我们总是铺画布色，读起来清楚。
                    background: true,
                    angle,
                    role: Role::EdgeLabel(i),
                });
            }
        }
        // 光晕（只在矢量后端画：终端没有半透明的宽线）：展平后的路径，画在边下面。
        if let (Some((w, color)), false) = (e.halo, u.cells) {
            prims.push(halo_path(
                flatten(
                    &EdgePath {
                        points: points.clone(),
                        curve,
                    },
                    12,
                ),
                w,
                color,
            ));
        }
        prims.push(Prim::Path {
            points,
            stroke: e.stroke,
            start: e.start,
            end: e.end,
            role: Role::Edge(i),
        });
    }

    // 6. 节点（与圆环分段）、节点标签。
    for (i, n) in net.nodes.iter().enumerate() {
        let mut paint = n.paint;
        if u.cells && paint.stroke_width.is_none_or(|w| w <= 0.0) {
            // 字符格没有"只有填充"的形状：框线用填充色画。
            paint.stroke = paint.fill.or(paint.stroke);
            paint.stroke_width = None;
        }
        if let (Some((w, color)), false) = (n.halo, u.cells) {
            prims.push(halo_path(
                super::shape::outline(n.shape, node_rects[i]),
                w,
                color,
            ));
        }
        prims.push(Prim::Shape {
            rect: node_rects[i],
            kind: ShapeKind::Node(n.shape),
            paint,
            role: Role::Node(i),
        });
        if !u.cells && n.shape == Symbol::Donut {
            prims.extend(donut_segments(i, node_rects[i], &n.donut));
        }
        prims.extend(match u.cells {
            true => super::port::cell_prims(i, n, &cell_ports[i]),
            false => super::port::prims(i, n, node_rects[i]),
        });
        if let (Some(l), Some(m), Some((r, angle))) =
            (&n.label, &node_labels[i], node_label_turned[i])
        {
            texts.push(Prim::Text {
                rect: r,
                label: m.label.clone(),
                align: Align::Center,
                font: m.font,
                color: l.color,
                background: l.background,
                angle,
                role: Role::Node(i),
            });
        }
        if let Some(icon) = &n.icon
            && let Some(m) = measure(icon, metrics, u)
        {
            texts.push(Prim::Text {
                rect: u.snap(around(node_rects[i], m.size, Placement::Center, (0.0, 0.0))),
                label: m.label,
                align: Align::Center,
                font: m.font,
                color: icon.color,
                background: false,
                angle: 0.0,
                role: Role::Node(i),
            });
        }
    }
    prims.extend(texts);

    // 7. 标题与图例摆在内容四周；再平移到留白之后，总尺寸。
    let mut geom = Geometry {
        prims,
        curve: Curve::Linear,
        edge_curves,
        theme: Some(if net.dark { "g6-dark" } else { "g6" }.to_string()),
        ..Geometry::default()
    };
    if let Some(content) = bounds(&geom) {
        let frame = super::plugins::frame_prims(&net.plugins, content, metrics, u);
        geom.prims.extend(frame);
    }
    if let Some(legend) = &net.plugins.legend {
        geom.legend = legend.items.iter().map(|it| it.members.clone()).collect();
    }
    let bounds = bounds(&geom);
    let [pt, pr, pb, pl] = if u.cells {
        [0.0, 1.0, 0.0, 1.0]
    } else {
        net.canvas.padding.map(|v| fin(v).clamp(0.0, 1_000.0))
    };
    if let Some(b) = bounds {
        // 不可信输入（坐标、半径、偏移给成 1e300）会让图大到画不了：超过上限直接报错，不往下传。
        if !(b.w.is_finite() && b.h.is_finite()) || b.w.max(b.h) > MAX_EXTENT * u.sx.max(u.sy) {
            return Err(Error::at(
                0,
                0,
                format!(
                    "graph extends {:.0}×{:.0}, more than the size limit",
                    b.w, b.h
                ),
            ));
        }
        let (dx, dy) = (pl - b.x, pt - b.y);
        let (dx, dy) = if u.cells {
            (dx.round(), dy.round())
        } else {
            (dx, dy)
        };
        geom.translate(dx, dy);
        geom.width = b.w + pl + pr;
        geom.height = b.h + pt + pb;
        if u.cells {
            geom.width = geom.width.ceil();
            geom.height = geom.height.ceil();
        }
    }
    // 8. 动画：id、流动、循环动效、过渡配置（字符格按这一档的每列像素换算）。
    super::animate::animate(&mut geom, net, u.cells.then(|| 1.0 / u.sx));
    Ok(geom)
}

/// 按布局类型算像素空间的位置。示例：`Preset` -> 用节点自己的坐标；`Grid` -> 网格。
fn run_layout(net: &Network, graph: &Graph) -> Result<Positions, Error> {
    run(&net.layout, net, graph)
}

/// 运行一个布局（流水线逐步运行）。示例：`Pipeline([mds, force])` -> 先 MDS，再以它为初值跑 force。
fn run(layout: &NetLayout, net: &Network, graph: &Graph) -> Result<Positions, Error> {
    let err = |e: graphlayout::LayoutError| Error::at(0, 0, format!("layout failed: {e}"));
    match layout {
        NetLayout::Preset => {
            let centers: Vec<graphlayout::Point> = net
                .nodes
                .iter()
                .map(|n| {
                    let (x, y) = n.position.unwrap_or((0.0, 0.0));
                    graphlayout::Point::new(x, y)
                })
                .collect();
            graph.validate().map_err(err)?;
            Ok(graphlayout::place::from_centers(graph, &centers))
        }
        NetLayout::Grid(l) => l.layout(graph).map_err(err),
        NetLayout::Circular(l) => l.layout(graph).map_err(err),
        NetLayout::Concentric(l) => l.layout(graph).map_err(err),
        NetLayout::Radial(l) => l.layout(graph).map_err(err),
        NetLayout::Dagre { layered, .. } => layered.layout(graph).map_err(err),
        NetLayout::Force(l) => l.layout(graph).map_err(err),
        NetLayout::D3Force(l) => l.layout(graph).map_err(err),
        NetLayout::Fruchterman(l) => l.layout(graph).map_err(err),
        NetLayout::Atlas2(l) => l.layout(graph).map_err(err),
        NetLayout::Mds(l) => l.layout(graph).map_err(err),
        NetLayout::Combined(l) => l.layout(graph).map_err(err),
        NetLayout::Tree(l) => l.layout(graph).map_err(err),
        NetLayout::Fishbone(l) => l.layout(graph).map_err(err),
        NetLayout::Snake(l) => l.layout(graph).map_err(err),
        NetLayout::Pipeline(steps) => {
            // 流水线不嵌套流水线（前端已展平），步数有上限。
            let mut last: Option<Positions> = None;
            for step in steps
                .iter()
                .filter(|s| !matches!(s, NetLayout::Pipeline(_)))
                .take(8)
            {
                let init: Vec<graphlayout::Point> = last
                    .as_ref()
                    .map(|p| p.nodes.iter().map(|r| r.center()).collect())
                    .unwrap_or_default();
                last = Some(run(&with_init(step, init), net, graph)?);
            }
            match last {
                Some(p) => Ok(p),
                None => run(&NetLayout::Preset, net, graph),
            }
        }
    }
}

/// 给力导向族换上初始位置（流水线里上一个布局的结果）；其他布局原样。
///
/// 示例：`with_init(Force(f), [p0, p1])` -> `Force(f)`，`f.init = [p0, p1]`；`Grid(g)` -> `Grid(g)`。
fn with_init(layout: &NetLayout, init: Vec<graphlayout::Point>) -> NetLayout {
    let mut l = layout.clone();
    match &mut l {
        NetLayout::Force(f) => f.init = init,
        NetLayout::D3Force(f) => f.init = init,
        NetLayout::Fruchterman(f) => f.init = init,
        NetLayout::Atlas2(f) => f.init = init,
        _ => {}
    }
    l
}

/// 像素路径 → 输出单位。GUI 原样；字符格展平贝塞尔、换算、首尾裁到字符格框上，曲线改直线段。
///
/// 一端有桩时端点就是桩的接点，不裁。
///
/// 示例：字符格、两点直线 `(16,16)`→`(96,16)`，节点框 `(0,0,4,2)`、`(10,0,4,2)` -> `[(4,1), (10,1)]`。
fn to_units(
    path: &EdgePath,
    u: Units,
    (sbox, sport): (EndBox, Option<CellPort>),
    (tbox, tport): (EndBox, Option<CellPort>),
) -> (Vec<Point>, Curve) {
    if !u.cells {
        return (path.points.clone(), path.curve);
    }
    let mut pts: Vec<Point> = flatten(path, 6).into_iter().map(|p| u.pt(p)).collect();
    let n = pts.len();
    if n < 2 {
        return (pts, Curve::Linear);
    }
    // 桩先就位：另一端朝着它裁。
    if let Some(p) = sport {
        pts[0] = p.attach;
    }
    if let Some(p) = tport {
        pts[n - 1] = p.attach;
    }
    if sport.is_none() {
        pts[0] = clip_end(sbox, pts[1]);
    }
    if tport.is_none() {
        pts[n - 1] = clip_end(tbox, pts[n - 2]);
    }
    // 去掉落在端点框里的中间点（贝塞尔起步的一小段在框内）。
    let inside =
        |r: &Rect, p: &Point| p.x > r.x && p.x < r.right() && p.y > r.y && p.y < r.bottom();
    let mut out = vec![pts[0]];
    out.extend(
        pts[1..n - 1]
            .iter()
            .filter(|p| !inside(&sbox.0, p) && !inside(&tbox.0, p))
            .copied(),
    );
    out.push(pts[n - 1]);
    (out, Curve::Linear)
}

/// 边的一端画出来的框与它的标签框（字符格）。
type EndBox = (Rect, Option<Rect>);

/// 边的一端：从 `from` 过来的线停在框上；线会穿过标签时停在"框 ∪ 标签"上，文字旁边不挤盲文点。
///
/// 示例：框 `(10,2,3,2)`、标签在上方一行、线从左边水平过来 -> `(10, 3)`；线从上方斜下来 -> 停在标签外。
fn clip_end((rect, label): EndBox, from: Point) -> Point {
    let p = clip(Symbol::Rect, rect, from, true);
    let through = |l: &Rect| {
        // 按标签一格宽的步子走一遍，够判断穿没穿过一行文字。
        let steps = (from.x - p.x).abs().max((from.y - p.y).abs() * 2.0).ceil();
        let steps = steps.clamp(1.0, 512.0) as usize;
        (1..=steps).any(|k| {
            let t = k as f64 / steps as f64;
            let (x, y) = (p.x + (from.x - p.x) * t, p.y + (from.y - p.y) * t);
            x > l.x && x < l.right() && y > l.y && y < l.bottom()
        })
    };
    match label.filter(through) {
        Some(label) => clip(Symbol::Rect, rect.union(&label), from, true),
        None => p,
    }
}

/// 字符格里横平竖直的直线、折线：`points` 是两端中心与中间拐点。吸附到格子中线后还有斜的段时返回 `None`，
/// 照旧画盲文。
///
/// 示例：两个中心同一行的节点 -> 一条水平线，首尾停在框上；中心差三行 -> `None`。
fn cell_straight(s: EndBox, t: EndBox, points: Vec<Point>) -> Option<Vec<Point>> {
    let points = snapped(points);
    let straight = points
        .windows(2)
        .all(|p| p[0].x == p[1].x || p[0].y == p[1].y);
    if !straight {
        return None;
    }
    cut_ends(s, t, points)
}

/// 吸附到格子中线（`floor + 0.5`），去掉重复的点。示例：`(1.2, 3.9)` -> `(1.5, 3.5)`。
fn snapped(points: impl IntoIterator<Item = Point>) -> Vec<Point> {
    let mut points: Vec<Point> = points
        .into_iter()
        .map(|p| Point::new(p.x.floor() + 0.5, p.y.floor() + 0.5))
        .collect();
    points.dedup();
    points
}

/// 字符格里的正交边：`s` / `t` 是两端的字符格框与标签框。从两端框的中心按 G6 orth 路由（经过控制点
/// `ctrl`、绕开加了留白 `pad` 的框），所有点吸附到格子中线（`floor + 0.5`，横竖关系不变），首尾裁到框的
/// 边界上：裁的是第一段离开 / 最后一段进入框的那一段，裁完仍是横竖段，终端画成框线并接到节点边框上。
/// 线离开框后马上进了自己的标签时裁到"框 ∪ 标签"上。路由退化（两端框重叠、全在框里）时返回 `None`，
/// 交给普通的换算。一端有桩（`ports`）时从桩那一格出发，垂直离开框。
///
/// 示例：`s (2,0,3,2)`、`t (8,4,3,2)`（无标签）-> `[(3.5,2), (3.5,5.5), (8,5.5)]`：从源框底边竖下来、
/// 横着进目标框左边。
fn cell_orth(
    s: EndBox,
    t: EndBox,
    ports: (Option<CellPort>, Option<CellPort>),
    ctrl: &[Point],
    pad: [f64; 4],
) -> Option<Vec<Point>> {
    let (rs, rt) = (s.0, t.0);
    // 先按真实中心路由（G6 靠"起点是不是框的中心"选路由方式），再吸附：拐点的坐标都取自端点或控制点，
    // 同一个坐标吸附到同一条中线，横竖关系不变。
    let from = |port: Option<CellPort>, r: Rect| port.map_or(r.center(), |p| p.cell);
    let (sc, tc) = (from(ports.0, rs), from(ports.1, rt));
    let mut pts = vec![sc];
    pts.extend(super::orth::orth(sc, tc, rs, rt, ctrl, pad));
    pts.push(tc);
    cut_ends(s, t, snapped(pts))
}

/// 从一端中心走到另一端中心的横竖折线，首尾裁到各自的框上。路线全在框里时返回 `None`。
///
/// 示例：`[(3.5,3), (9.5,3)]`、框 `(2,2,3,2)` 与 `(8,2,3,2)` -> `[(5,3), (8,3)]`。
fn cut_ends((rs, slabel): EndBox, (rt, tlabel): EndBox, pts: Vec<Point>) -> Option<Vec<Point>> {
    if pts.len() < 2 {
        return None;
    }
    let inside = |r: &Rect, p: Point| p.x > r.x && p.x < r.right() && p.y > r.y && p.y < r.bottom();
    // 第一段离开源框的线段 `a → b`（a 在框里、b 不在）与框边界的交点。
    let exit = |r: &Rect, a: Point, b: Point| -> Point {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let mut t = 1.0f64;
        if dx > 0.0 {
            t = t.min((r.right() - a.x) / dx);
        } else if dx < 0.0 {
            t = t.min((r.x - a.x) / dx);
        }
        if dy > 0.0 {
            t = t.min((r.bottom() - a.y) / dy);
        } else if dy < 0.0 {
            t = t.min((r.y - a.y) / dy);
        }
        let t = t.clamp(0.0, 1.0);
        Point::new(a.x + dx * t, a.y + dy * t)
    };
    // 从 `pts` 的开头裁到框 `r`：第一段离开框的线段下标与交点。
    let cut = |pts: &[Point], r: &Rect| -> Option<(usize, Point)> {
        let k = (0..pts.len() - 1).find(|&k| !inside(r, pts[k + 1]))?;
        Some((k, exit(r, pts[k], pts[k + 1])))
    };
    // 先裁到节点框；离开节点框后马上进了自己的标签（标签在框下方、线竖着出来）时改裁到"框 ∪ 标签"，
    // 线不从文字中间穿过。标签在别处时仍接在节点框上（"框 ∪ 标签"的外接矩形会把从侧面进来的线
    // 截在比标签更远的地方）。
    let end = |pts: &[Point], node: &Rect, label: Option<Rect>| -> Option<(usize, Point)> {
        let (k, p) = cut(pts, node)?;
        let Some(label) = label else {
            return Some((k, p));
        };
        let b = pts[k + 1];
        let len = (b.x - p.x).hypot(b.y - p.y);
        let into_label = len > 1e-9 && {
            let s = 0.5_f64.min(len) / len;
            inside(
                &label,
                Point::new(p.x + (b.x - p.x) * s, p.y + (b.y - p.y) * s),
            )
        };
        if into_label {
            cut(pts, &node.union(&label))
        } else {
            Some((k, p))
        }
    };
    let n = pts.len();
    let (first, start) = end(&pts, &rs, slabel)?;
    let rev: Vec<Point> = pts.iter().rev().copied().collect();
    let (k2, stop) = end(&rev, &rt, tlabel)?;
    let last = n - 1 - k2;
    if first + 1 > last {
        return None;
    }
    let mut out = vec![start];
    out.extend_from_slice(&pts[first + 1..last]);
    out.push(stop);
    out.dedup();
    (out.len() >= 2).then_some(out)
}

/// 字符格里边标签的框：从 `ratio` 起沿路径 `along`（输出单位）向两侧每次挪 0.1，取第一个不压住节点框的
/// 位置。终端里标签占整行文字、铺底色，压在节点上就把节点盖住了；整条边都贴着节点（两个节点挨着的短边）
/// 时没有地方放，返回 `None`，这条边的标签在终端里不画。
///
/// 示例：竖直的边 `(5,0)`→`(5,10)`、节点框 `(3,4,5,2)` 压住中点、标签 3×1 -> 挪到比例 0.3 处的 `(4,2,3,1)`。
fn cell_edge_label(
    along: &[Point],
    ratio: f64,
    size: (f64, f64),
    nodes: &[Rect],
    u: Units,
) -> Option<Rect> {
    /// 相对 `ratio` 依次尝试的偏移：先中间，再左右交替往外。
    const SHIFTS: [f64; 9] = [0.0, -0.1, 0.1, -0.2, 0.2, -0.3, 0.3, -0.4, 0.4];
    let ratio = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.5
    };
    SHIFTS
        .iter()
        .map(|d| ratio + d)
        .filter(|t| (0.0..=1.0).contains(t))
        .map(|t| u.snap(on_edge(point_at(along, t).0, size, (0.0, 0.0))))
        .find(|r| !nodes.iter().any(|n| n.overlaps(r)))
}

/// 光晕：沿 `points` 的宽描边（装饰角色，不算节点 / 边）。示例：圆的轮廓、宽 12 -> 一圈 12px 的浅色环。
fn halo_path(points: Vec<Point>, width: f64, color: vizshape::style::Rgb) -> Prim {
    Prim::Path {
        points,
        stroke: Stroke {
            kind: LineKind::Solid,
            color: Some(color),
            width: Some(width.clamp(0.0, 200.0) as f32),
        },
        start: Marker::None,
        end: Marker::None,
        role: Role::Decoration,
    }
}

/// 圆环分段：在外半径与内半径（一半）之间画粗弧线，按值的比例从正上方顺时针。
///
/// 示例：两段 `[1, 1]` -> 左右两个半圆弧，各自的颜色。
fn donut_segments(i: usize, r: Rect, segs: &[(f64, vizshape::style::Rgb)]) -> Vec<Prim> {
    let total: f64 = segs
        .iter()
        .map(|(v, _)| v.max(0.0))
        .filter(|v| v.is_finite())
        .sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let c = r.center();
    let ro = r.w.min(r.h) / 2.0;
    let mid = ro * 0.75;
    let mut a = -std::f64::consts::FRAC_PI_2;
    let mut out = Vec::new();
    for &(v, color) in segs {
        let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
        let span = v / total * 2.0 * std::f64::consts::PI;
        if span <= 0.0 {
            continue;
        }
        let steps = ((span / 0.15).ceil() as usize).clamp(2, 64);
        let points = (0..=steps)
            .map(|k| {
                let t = a + span * k as f64 / steps as f64;
                Point::new(c.x + mid * t.cos(), c.y + mid * t.sin())
            })
            .collect();
        out.push(Prim::Path {
            points,
            stroke: Stroke {
                kind: LineKind::Solid,
                color: Some(color),
                width: Some((ro * 0.5) as f32),
            },
            start: Marker::None,
            end: Marker::None,
            role: Role::Node(i),
        });
        a += span;
    }
    out
}

/// 所有图元的外接矩形。示例：一个 `(10,10,20,20)` 的形状 -> `(10,10,20,20)`。
fn bounds(g: &Geometry) -> Option<Rect> {
    let mut b: Option<Rect> = None;
    let mut add = |r: Rect| {
        if r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite() {
            b = Some(b.map_or(r, |o| o.union(&r)));
        }
    };
    for p in &g.prims {
        match p {
            Prim::Shape { rect, .. } => add(*rect),
            // 转过的标签按转后的外接矩形算。
            Prim::Text { rect, angle, .. } => add(turned_bounds(*rect, *angle)),
            Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                for q in points {
                    add(Rect::new(q.x, q.y, 0.0, 0.0));
                }
            }
        }
    }
    b
}
