//! [`Network`] → vizshape [`Geometry`]：布局、combo 框、边路径、标签。
//!
//! 布局总在像素空间做（G6 的选项都是 px）；输出单位由 [`Units`] 决定：GUI 1:1，字符格按
//! [`CellScale`] 把像素换成列 / 行。字符格里节点至少 3×2 格，标签在框里（`center`）时框长到放得下
//! 文字——这些放大后的尺寸先换回像素再布局，所以间距按放大后的框算，不会挤在一起。

use super::edge::{self, EdgePath, flatten, point_at};
use super::label::{around, on_edge};
use super::shape::clip;
use super::{ComboShape, NetLabel, NetLayout, Network, Placement};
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
struct Units {
    /// 字符格输出（坐标取整、框线画在外接矩形上）。
    cells: bool,
    /// 横向比例。
    sx: f64,
    /// 纵向比例。
    sy: f64,
}

impl Units {
    /// 像素点 → 输出单位。示例：字符格 8px/列、16px/行，`(80, 32)` -> `(10, 2)`。
    fn pt(&self, p: Point) -> Point {
        Point::new(p.x * self.sx, p.y * self.sy)
    }
    /// 字符格时取整到格子边界。示例：`(1.4, 2.6, 3.2, 1.0)` -> `(1, 3, 3, 1)`。
    fn snap(&self, r: Rect) -> Rect {
        if self.cells {
            Rect::new(
                r.x.round(),
                r.y.round(),
                r.w.round().max(1.0),
                r.h.round().max(1.0),
            )
        } else {
            r
        }
    }
}

/// 一个标签的测量结果。
struct Measured {
    /// 文字。
    label: Label,
    /// 字体。
    font: Font,
    /// 尺寸（输出单位）。
    size: (f64, f64),
}

/// 测量标签（输出单位）；空文字返回 `None`。示例：`"node-1"`、字符格 -> 6×1。
fn measure(l: &NetLabel, metrics: &dyn Metrics, u: Units) -> Option<Measured> {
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
    build(
        net,
        metrics,
        Units {
            cells: false,
            sx: 1.0,
            sy: 1.0,
        },
    )
}

/// 字符格布局：按 `scale` 把像素换成列 / 行，`metrics` 是字符格度量。
///
/// 示例：`layout_cells(&net, &CellMetrics, CELL_SCALES[0])` -> 32px 的节点是 4×2 格。
pub fn layout_cells(
    net: &Network,
    metrics: &dyn Metrics,
    scale: CellScale,
) -> Result<Geometry, Error> {
    let pos = |v: f64, d: f64| if v.is_finite() && v > 0.0 { v } else { d };
    build(
        net,
        metrics,
        Units {
            cells: true,
            sx: 1.0 / pos(scale.px_per_col, 8.0),
            sy: 1.0 / pos(scale.px_per_row, 16.0),
        },
    )
}

/// 布局主流程。示例：见 [`layout`]。
fn build(net: &Network, metrics: &dyn Metrics, u: Units) -> Result<Geometry, Error> {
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
            let (w, h) = (
                fin(n.size.0).clamp(1.0, 1_000.0),
                fin(n.size.1).clamp(1.0, 1_000.0),
            );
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
            (cw / u.sx, ch / u.sy)
        })
        .collect();

    // 2. 布局（像素）。
    let pad_max = |p: &[f64; 4]| p.iter().copied().map(fin).fold(0.0, f64::max);
    // antv-dagre 的节点间距算在节点尺寸里（见 [`NetLayout::Dagre::node_pad`]）。
    let (pad_x, pad_y) = match net.layout {
        NetLayout::Dagre { node_pad, .. } => (
            fin(node_pad.0).clamp(0.0, 1e4),
            fin(node_pad.1).clamp(0.0, 1e4),
        ),
        _ => (0.0, 0.0),
    };
    let graph = Graph {
        nodes: net
            .nodes
            .iter()
            .zip(&node_px)
            .map(|(n, &(w, h))| LNode {
                width: w + 2.0 * pad_x,
                height: h + 2.0 * pad_y,
                cluster: n.combo.filter(|&c| c < net.combos.len()),
            })
            .collect(),
        edges: net
            .edges
            .iter()
            .filter(|e| e.source < net.nodes.len() && e.target < net.nodes.len())
            .map(|e| LEdge::new(e.source, e.target))
            .collect(),
        clusters: net
            .combos
            .iter()
            .map(|c| Cluster {
                parent: c.parent.filter(|&p| p < net.combos.len()),
                padding: pad_max(&c.padding),
            })
            .collect(),
    };
    let laid = run_layout(net, &graph)?;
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
        .zip(&node_px)
        .map(|(c, &(w, h))| {
            let c = u.pt(*c);
            u.snap(Rect::new(
                c.x - w * u.sx / 2.0,
                c.y - h * u.sy / 2.0,
                w * u.sx,
                h * u.sy,
            ))
        })
        .collect();
    let node_px_rects: Vec<Rect> = centers_px
        .iter()
        .zip(&node_px)
        .map(|(c, &(w, h))| Rect::new(c.x - w / 2.0, c.y - h / 2.0, w, h))
        .collect();
    let offset = |l: &NetLabel| {
        if u.cells {
            (0.0, 0.0)
        } else {
            (fin(l.offset.0), fin(l.offset.1))
        }
    };
    let node_label_rects: Vec<Option<Rect>> = net
        .nodes
        .iter()
        .zip(&node_labels)
        .zip(&node_rects)
        .map(|((n, m), r)| {
            let (l, m) = (n.label.as_ref()?, m.as_ref()?);
            Some(u.snap(around(*r, m.size, l.placement, offset(l))))
        })
        .collect();

    // 字符格里边的端点裁到"节点框 ∪ 节点标签"上：标签在框外一行，线从框边出发会穿过标签那一行，
    // 盲文点挤在字旁边读不清；GUI 里线细、标签有间距，仍按节点轮廓裁（与 G6 一致）。
    let clip_rects: Vec<Rect> = node_rects
        .iter()
        .zip(&node_label_rects)
        .map(|(r, l)| match (u.cells, l) {
            (true, Some(l)) => r.union(l),
            _ => *r,
        })
        .collect();
    let mut prims: Vec<Prim> = Vec::new();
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
            if let Some(l) = node_label_rects[i] {
                grow(&mut content, c, l);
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
        let [pt, pr, pb, pl] = combo.padding.map(|v| fin(v).max(0.0));
        // 字符格里内边距至少一格：否则成员的框线压在 combo 的框线上。
        let (min_x, min_y) = if u.cells { (1.0, 1.0) } else { (0.0, 0.0) };
        let side = |p: f64, s: f64, m: f64| (p * s).max(m);
        let padded = Rect::new(
            inner.x - side(pl, u.sx, min_x),
            inner.y - side(pt, u.sy, min_y),
            inner.w + side(pl, u.sx, min_x) + side(pr, u.sx, min_x),
            inner.h + side(pt, u.sy, min_y) + side(pb, u.sy, min_y),
        );
        let (rect, kind) = match (combo.shape, u.cells) {
            (ComboShape::Circle, false) => {
                let d = (padded.w.powi(2) + padded.h.powi(2)).sqrt();
                let cc = padded.center();
                (
                    Rect::new(cc.x - d / 2.0, cc.y - d / 2.0, d, d),
                    ShapeKind::Node(Symbol::Circle),
                )
            }
            // 字符格画不出大圆：圆 combo 也画成框。
            _ => (u.snap(padded), ShapeKind::Cluster),
        };
        combo_rects[c] = Some(rect);
        let mut outer = rect;
        if let Some(l) = &combo.label
            && let Some(m) = measure(l, metrics, u)
        {
            let lr = u.snap(around(rect, m.size, l.placement, offset(l)));
            outer = outer.union(&lr);
            texts.push(Prim::Text {
                rect: lr,
                label: m.label,
                align: Align::Center,
                font: m.font,
                color: l.color,
                background: l.background,
                role: Role::Cluster(c),
            });
        }
        if let Some(p) = combo.parent.filter(|&p| p < nc) {
            grow(&mut content, p, outer);
        }
        combo_prims.push((
            depth[c],
            Prim::Shape {
                rect,
                kind,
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
    let dagre_points = matches!(
        net.layout,
        NetLayout::Dagre {
            control_points: true,
            ..
        }
    );
    let mut li = 0usize;
    for (i, e) in net.edges.iter().enumerate() {
        if e.source >= net.nodes.len() || e.target >= net.nodes.len() {
            continue;
        }
        let laid_edge = laid.edges.get(li);
        li += 1;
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
        let sgeom = (node_px_rects[e.source], net.nodes[e.source].shape);
        let tgeom = (node_px_rects[e.target], net.nodes[e.target].shape);
        let path = edge::route(e, sgeom, tgeom, &ctrl);
        let (points, curve) = to_units(&path, u, &clip_rects, e.source, e.target);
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
            let (at, _) = point_at(&along, ratio);
            texts.push(Prim::Text {
                rect: u.snap(on_edge(at, m.size, offset(l))),
                label: m.label,
                align: Align::Center,
                font: m.font,
                color: l.color,
                // 有意偏离：G6 默认不铺底色（标签被线穿过）；我们总是铺画布色，读起来清楚。
                background: true,
                role: Role::EdgeLabel(i),
            });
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
        if let (Some(l), Some(m), Some(r)) = (&n.label, &node_labels[i], node_label_rects[i]) {
            texts.push(Prim::Text {
                rect: r,
                label: m.label.clone(),
                align: Align::Center,
                font: m.font,
                color: l.color,
                background: l.background,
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
                role: Role::Node(i),
            });
        }
    }
    prims.extend(texts);

    // 7. 平移到留白之后，总尺寸。
    let mut geom = Geometry {
        prims,
        curve: Curve::Linear,
        edge_curves,
        theme: Some(if net.dark { "g6-dark" } else { "g6" }.to_string()),
        ..Geometry::default()
    };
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
    Ok(geom)
}

/// 按布局类型算像素空间的位置。示例：`Preset` -> 用节点自己的坐标；`Grid` -> 网格。
fn run_layout(net: &Network, graph: &Graph) -> Result<Positions, Error> {
    let err = |e: graphlayout::LayoutError| Error::at(0, 0, format!("layout failed: {e}"));
    match &net.layout {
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
    }
}

/// 像素路径 → 输出单位。GUI 原样；字符格展平贝塞尔、换算、首尾裁到字符格框上，曲线改直线段。
///
/// 示例：字符格、两点直线 `(16,16)`→`(96,16)`，节点框 `(0,0,4,2)`、`(10,0,4,2)` -> `[(4,1), (10,1)]`。
fn to_units(path: &EdgePath, u: Units, rects: &[Rect], s: usize, t: usize) -> (Vec<Point>, Curve) {
    if !u.cells {
        return (path.points.clone(), path.curve);
    }
    let mut pts: Vec<Point> = flatten(path, 6).into_iter().map(|p| u.pt(p)).collect();
    let n = pts.len();
    if n < 2 {
        return (pts, Curve::Linear);
    }
    let (rs, rt) = (rects[s], rects[t]);
    pts[0] = clip(Symbol::Rect, rs, pts[1], true);
    pts[n - 1] = clip(Symbol::Rect, rt, pts[n - 2], true);
    // 去掉落在端点框里的中间点（贝塞尔起步的一小段在框内）。
    let inside =
        |r: &Rect, p: &Point| p.x > r.x && p.x < r.right() && p.y > r.y && p.y < r.bottom();
    let mut out = vec![pts[0]];
    out.extend(
        pts[1..n - 1]
            .iter()
            .filter(|p| !inside(&rs, p) && !inside(&rt, p))
            .copied(),
    );
    out.push(pts[n - 1]);
    (out, Curve::Linear)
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
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => add(*rect),
            Prim::Path { points, .. } => {
                for q in points {
                    add(Rect::new(q.x, q.y, 0.0, 0.0));
                }
            }
        }
    }
    b
}
