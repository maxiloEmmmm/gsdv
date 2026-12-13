//! 关系 mark：sankey（桑基图）、chord（和弦图）、forceGraph（力导向图），以及它们用到的
//! 形状 `ribbon`（polygon）和 `smooth`（link）。移植 G2 `src/mark/{sankey,chord,forceGraph}.ts`、
//! `src/shape/polygon/ribbon.ts`、`src/shape/link/smooth.ts`（MIT 许可）。
//!
//! 与层级 mark 一样是复合 mark：`expand` 里算好布局，展开成 polygon / link / point。

use super::hierarchy::{
    RowVec, composite_mark, fix_expr, merge_tooltip, push_scalars, raw_data, rows_opt, set_field,
    sub_object, usable_text,
};
use super::*;
use crate::canvas::Resolution;
use crate::graph::{arc, sankey};
use crate::opt;

/// 图数据：数组视为边（G2 `normalizeGraphData`），对象取 `links` / `nodes`。
fn graph_data(mark: &Opt) -> (Vec<Opt>, Option<Vec<Opt>>) {
    match raw_data(mark) {
        Opt::Arr(a) => (a, None),
        o @ Opt::Obj(_) => (
            o.get("links").arr().to_vec(),
            (!o.get("nodes").is_null()).then(|| o.get("nodes").arr().to_vec()),
        ),
        _ => (Vec::new(), None),
    }
}

/// 读取一个键：值转成字符串 id。
fn id_of(o: &Opt, field: &str) -> Option<String> {
    match o.get(field) {
        Opt::Str(s) => Some(s.to_string()),
        Opt::Num(n) => Some(crate::format::shortest(*n)),
        Opt::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// 一条边：源、目标、值、原始数据。
struct Edge {
    source: String,
    target: String,
    value: f64,
    data: Opt,
}

/// G2 `initializeData`：按 encode.source / target / value 读边；没有节点时从边生成 `{key}` 节点。
/// 返回 (边, 节点 id 列表, 节点原始数据)。
fn initialize(mark: &Opt, node_key: &str) -> (Vec<Edge>, Vec<String>, Vec<Opt>) {
    let encode = mark.get("encode");
    let (links, nodes) = graph_data(mark);
    let field = |k: &str, d: &str| encode.get(k).str().unwrap_or(d).to_string();
    let (sf, tf, vf) = (
        field("source", "source"),
        field("target", "target"),
        field("value", "value"),
    );
    let edges: Vec<Edge> = links
        .iter()
        .filter_map(|l| {
            Some(Edge {
                source: id_of(l, &sf)?,
                target: id_of(l, &tf)?,
                value: l.get(&vf).num().unwrap_or(f64::NAN),
                data: l.clone(),
            })
        })
        .collect();
    match nodes {
        Some(nodes) => {
            let ids: Vec<String> = nodes
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    id_of(n, node_key)
                        .or_else(|| id_of(n, "id"))
                        .or_else(|| id_of(n, "key"))
                        .or_else(|| id_of(n, "name"))
                        .unwrap_or_else(|| i.to_string())
                })
                .collect();
            (edges, ids, nodes)
        }
        None => {
            // G2 `initializeData`：`new Set([...sources, ...targets])`——先全部源、再全部目标
            // （节点顺序决定列内初始顺序，进而决定松弛后的上下次序）。
            let mut ids: Vec<String> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for id in edges
                .iter()
                .map(|e| &e.source)
                .chain(edges.iter().map(|e| &e.target))
            {
                if seen.insert(id.as_str()) {
                    ids.push(id.clone());
                }
            }
            let datas = ids
                .iter()
                .map(|id| opt! {node_key => id.as_str()})
                .collect();
            (edges, ids, datas)
        }
    }
}

/// 节点 key 的字段名（`encode.nodeKey`，G2 默认 `d.key`）。
fn node_key(encode: &Opt, default: &str) -> String {
    encode.get("nodeKey").str().unwrap_or(default).to_string()
}

/// 节点 / 边多边形：每个顶点一行，用 `series` 字段把同一图元的顶点连起来。
fn polygon_rows(base: &RowVec, series: &str, xs: &[f64], ys: &[f64], out: &mut Vec<RowVec>) {
    for (x, y) in xs.iter().zip(ys) {
        let mut row = base.clone();
        set_field(&mut row, "_series", series.to_string());
        set_field(&mut row, "x", *x);
        set_field(&mut row, "y", *y);
        out.push(row);
    }
}

fn identity_xy() -> Opt {
    opt! {"x" => opt!{"type" => "identity"}, "y" => opt!{"type" => "identity"}}
}

// ---------------------------------------------------------------------------
// sankey
// ---------------------------------------------------------------------------

/// 桑基图（G2 sankey）。
pub struct Sankey;
composite_mark!(Sankey);

impl Mark for Sankey {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let encode = mark.get("encode");
        let layout = mark.get("layout");
        let style = mark.get("style");
        let key = node_key(encode, "key");
        let (edges, ids, datas) = initialize(mark, &key);
        if edges.is_empty() {
            return Vec::new();
        }
        let index: std::collections::HashMap<&str, usize> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        let mut links: Vec<sankey::SLink> = edges
            .iter()
            .filter_map(|e| {
                Some(sankey::SLink {
                    source: *index.get(e.source.as_str())?,
                    target: *index.get(e.target.as_str())?,
                    value: if e.value.is_nan() { 0.0 } else { e.value },
                    ..Default::default()
                })
            })
            .collect();
        let num = |k: &str, d: f64| layout.get(k).num().unwrap_or(d);
        let options = sankey::SankeyOptions {
            align: sankey::Align::parse(layout.get("nodeAlign").str().unwrap_or("justify")),
            node_width: num("nodeWidth", 0.02),
            node_padding: num("nodePadding", 0.02),
            // 松弛迭代夹到 1000（每次迭代扫全部节点与边）。
            iterations: (num("iterations", 6.0).max(0.0) as usize).min(1000),
        };
        let Ok(nodes) = sankey::layout(ids.len(), &mut links, options) else {
            return Vec::new();
        };
        let mut node_rows = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let mut base = RowVec::new();
            push_scalars(&datas[i], &mut base);
            set_field(&mut base, &key, ids[i].clone());
            set_field(&mut base, "value", n.value);
            set_field(&mut base, "depth", n.depth as f64);
            set_field(&mut base, "x0", n.x0);
            set_field(&mut base, "x1", n.x1);
            set_field(&mut base, "y0", n.y0);
            set_field(&mut base, "y1", n.y1);
            polygon_rows(
                &base,
                &ids[i],
                &[n.x0, n.x1, n.x1, n.x0],
                &[n.y0, n.y0, n.y1, n.y1],
                &mut node_rows,
            );
        }
        let mut link_rows = Vec::new();
        for (i, l) in links.iter().enumerate() {
            let mut base = RowVec::new();
            push_scalars(&edges[i].data, &mut base);
            set_field(&mut base, "source", ids[l.source].clone());
            set_field(&mut base, "target", ids[l.target].clone());
            set_field(&mut base, "value", l.value);
            let (sx, tx) = (nodes[l.source].x1, nodes[l.target].x0);
            let o = l.width / 2.0;
            polygon_rows(
                &base,
                &format!("link{i}"),
                &[sx, sx, tx, tx],
                &[l.y0 + o, l.y0 - o, l.y1 + o, l.y1 - o],
                &mut link_rows,
            );
        }
        let node_encode = sub_object(encode, "node");
        let link_encode = sub_object(encode, "link");
        // 标签：左半边的节点标在右侧，右半边的标在左侧。
        let mut label_style = sub_object(style, "label");
        let spacing = label_style.get("spacing").num().unwrap_or(5.0);
        let text = match label_style.get("text") {
            t if usable_text(t) => t.clone(),
            _ => Opt::from(key.as_str()),
        };
        if let Some(o) = label_style.as_obj_mut() {
            o.remove("spacing");
            o.remove("text");
        }
        let mut label = opt! {
            "text" => text,
            "position" => "d.x0 < 0.5 ? \"right\" : \"left\"",
            "dx" => format!("d.x0 < 0.5 ? {spacing} : -{spacing}"),
            // 像素后端的 G2 默认（终端忽略 `_pixel`）：标签写在节点外侧、字号 10。
            "_pixel" => opt!{
                "textAlign" => "d.x0 < 0.5 ? \"start\" : \"end\"",
                "fontSize" => 10.0,
            },
        };
        label.merge(&label_style);
        let mut labels = vec![label];
        labels.extend(mark.get("nodeLabels").arr().iter().map(fix_expr));
        let mut ne = opt! {"x" => "x", "y" => "y", "series" => "_series", "key" => key.as_str()};
        ne.merge(&node_encode);
        ne.obj_mut().set("color", color_or(&node_encode, &key));
        let node = opt! {
            "type" => "polygon",
            "data" => rows_opt(node_rows),
            "encode" => ne,
            "scale" => identity_xy().merged(&fix_expr(mark.get("scale"))),
            "style" => sub_object(style, "node"),
            // 像素后端的 G2 默认样式（`style` 覆盖它；终端忽略）。
            "_pixelStyle" => opt!{"stroke" => "#000"},
            "labels" => Opt::Arr(labels),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "node"),
                opt!{"title" => key.as_str(), "items" => vec![opt!{"field" => "value"}]},
            ),
            "axis" => false,
            "legend" => false,
        };
        let mut le = opt! {"x" => "x", "y" => "y", "series" => "_series", "shape" => "ribbon"};
        le.merge(&link_encode);
        let mut ls = opt! {"lineWidth" => 0.0};
        if link_encode.get("color").is_null() {
            ls.obj_mut().set("fill", Opt::from("#aaa"));
        }
        ls.merge(&sub_object(style, "link"));
        let link = opt! {
            "type" => "polygon",
            "data" => rows_opt(link_rows),
            "encode" => le,
            "scale" => identity_xy(),
            "style" => ls,
            "_pixelStyle" => opt!{"fillOpacity" => 0.5},
            "labels" => fix_expr(mark.get("linkLabels")),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "link"),
                opt!{"title" => "", "items" => vec![
                    opt!{"field" => "source"}, opt!{"field" => "target"}, opt!{"field" => "value"},
                ]},
            ),
            "axis" => false,
            "legend" => false,
        };
        // G2 先画节点再画边（边半透明）；终端里没有真正的透明，边先画、节点压在上面更清楚。
        vec![link, node]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

/// 节点颜色编码：用户给了就用，否则按节点 key。
fn color_or(node_encode: &Opt, key: &str) -> Opt {
    match node_encode.get("color") {
        Opt::Null => Opt::from(key),
        c => c.clone(),
    }
}

trait ObjMut {
    fn as_obj_mut(&mut self) -> Option<&mut crate::opts::Obj>;
}

impl ObjMut for Opt {
    fn as_obj_mut(&mut self) -> Option<&mut crate::opts::Obj> {
        match self {
            Opt::Obj(o) => Some(o),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// chord
// ---------------------------------------------------------------------------

/// 和弦图（G2 chord）：节点沿圆周按流量分段，边是穿过圆心的弦带。
pub struct Chord;
composite_mark!(Chord);

impl Mark for Chord {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let encode = mark.get("encode");
        let layout = mark.get("layout");
        let style = mark.get("style");
        let key = node_key(encode, "key");
        let (edges, ids, datas) = initialize(mark, &key);
        if ids.is_empty() {
            return Vec::new();
        }
        let mut nodes: Vec<arc::ArcNode> = ids
            .iter()
            .map(|id| arc::ArcNode {
                id: id.clone(),
                ..Default::default()
            })
            .collect();
        let mut arcs: Vec<arc::ArcEdge> = edges
            .iter()
            .map(|e| arc::ArcEdge {
                source: e.source.clone(),
                target: e.target.clone(),
                value: e.value,
                ..Default::default()
            })
            .collect();
        let options = arc::ArcOptions {
            y: layout.get("y").num().unwrap_or(0.0),
            thickness: layout.get("nodeWidthRatio").num().unwrap_or(0.05),
            margin_ratio: layout.get("nodePaddingRatio").num().unwrap_or(0.1),
            sort_by: layout.get("sortBy").str().map(str::to_string),
        };
        arc::layout(&mut nodes, &mut arcs, &options);
        let data_of = |id: &str| ids.iter().position(|i| i == id).map(|i| &datas[i]);
        let mut node_rows = Vec::new();
        for n in &nodes {
            let mut base = RowVec::new();
            if let Some(d) = data_of(&n.id) {
                push_scalars(d, &mut base);
            }
            set_field(&mut base, &key, n.id.clone());
            set_field(&mut base, "value", n.value);
            polygon_rows(&base, &n.id, &n.x, &n.y, &mut node_rows);
        }
        let mut link_rows = Vec::new();
        for (i, a) in arcs.iter().enumerate() {
            let mut base = RowVec::new();
            push_scalars(&edges[i].data, &mut base);
            set_field(&mut base, "source", a.source.clone());
            set_field(&mut base, "target", a.target.clone());
            set_field(&mut base, "value", a.value);
            polygon_rows(&base, &format!("link{i}"), &a.x, &a.y, &mut link_rows);
        }
        let node_encode = sub_object(encode, "node");
        let link_encode = sub_object(encode, "link");
        let mut label_style = sub_object(style, "label");
        let text = match label_style.get("text") {
            t if usable_text(t) => t.clone(),
            _ => Opt::from(key.as_str()),
        };
        if let Some(o) = label_style.as_obj_mut() {
            o.remove("text");
        }
        let mut label = opt! {"text" => text, "position" => "outside", "fontSize" => 10};
        label.merge(&label_style);
        let mut labels = vec![label];
        labels.extend(mark.get("nodeLabels").arr().iter().map(fix_expr));
        let mut le = opt! {"x" => "x", "y" => "y", "series" => "_series", "shape" => "ribbon", "color" => "source"};
        le.merge(&link_encode);
        let mut ls = opt! {"opacity" => 0.5};
        ls.merge(&sub_object(style, "link"));
        let link = opt! {
            "type" => "polygon",
            "data" => rows_opt(link_rows),
            "encode" => le,
            "scale" => identity_xy(),
            "style" => ls,
            "labels" => fix_expr(mark.get("linkLabels")),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "link"),
                opt!{"title" => "", "items" => vec![
                    opt!{"field" => "source"}, opt!{"field" => "target"}, opt!{"field" => "value"},
                ]},
            ),
            "axis" => false,
            "legend" => false,
        };
        // G2：给标签留 20px，外半径 = (短边 - 20) / 短边（短边取视图的粗略绘图区，prepare 记在 `_roughSize`）。
        let rough = mark.get("_roughSize").arr();
        let min_len = rough
            .iter()
            .filter_map(Opt::num)
            .fold(f64::INFINITY, f64::min);
        let outer_radius = if min_len.is_finite() && min_len > 40.0 {
            (min_len - 20.0) / min_len
        } else {
            0.9
        };
        let mut ne = opt! {"x" => "x", "y" => "y", "series" => "_series", "key" => key.as_str()};
        ne.merge(&node_encode);
        ne.obj_mut().set("color", color_or(&node_encode, &key));
        let node = opt! {
            "type" => "polygon",
            "data" => rows_opt(node_rows),
            "encode" => ne,
            "scale" => identity_xy().merged(&fix_expr(mark.get("scale"))),
            "style" => sub_object(style, "node"),
            "coordinate" => opt!{
                "type" => "polar",
                "outerRadius" => outer_radius,
                "startAngle" => -std::f64::consts::PI * 2.0,
                "endAngle" => 0.0,
            },
            "labels" => Opt::Arr(labels),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "node"),
                opt!{"title" => key.as_str(), "items" => vec![opt!{"field" => "value"}]},
            ),
            "axis" => false,
            "legend" => false,
        };
        vec![link, node]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

// ---------------------------------------------------------------------------
// forceGraph
// ---------------------------------------------------------------------------

/// 力导向图（G2 forceGraph）：确定性的 d3-force 模拟（固定 300 步），节点为 point，边为 link。
pub struct ForceGraph;
composite_mark!(ForceGraph);

impl Mark for ForceGraph {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let encode = mark.get("encode");
        let layout = mark.get("layout");
        let style = mark.get("style");
        let key = node_key(encode, "id");
        let (edges, ids, datas) = initialize(mark, &key);
        if ids.is_empty() {
            return Vec::new();
        }
        let index: std::collections::HashMap<&str, usize> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        let pairs: Vec<(usize, usize)> = edges
            .iter()
            .filter_map(|e| {
                Some((
                    *index.get(e.source.as_str())?,
                    *index.get(e.target.as_str())?,
                ))
            })
            .collect();
        let pos = force_positions(ids.len(), &pairs, layout);
        let node_rows: Vec<RowVec> = (0..ids.len())
            .map(|i| {
                let mut row = RowVec::new();
                push_scalars(&datas[i], &mut row);
                set_field(&mut row, &key, ids[i].clone());
                set_field(&mut row, "x", pos[i].0);
                set_field(&mut row, "y", pos[i].1);
                row
            })
            .collect();
        let link_rows: Vec<RowVec> = edges
            .iter()
            .filter_map(|e| {
                let (s, t) = (
                    *index.get(e.source.as_str())?,
                    *index.get(e.target.as_str())?,
                );
                let mut row = RowVec::new();
                push_scalars(&e.data, &mut row);
                set_field(&mut row, "source", e.source.clone());
                set_field(&mut row, "target", e.target.clone());
                set_field(&mut row, "x", pos[s].0);
                set_field(&mut row, "x1", pos[t].0);
                set_field(&mut row, "y", pos[s].1);
                set_field(&mut row, "y1", pos[t].1);
                Some(row)
            })
            .collect();
        let mut le = opt! {"x" => "x", "x1" => "x1", "y" => "y", "y1" => "y1"};
        le.merge(&sub_object(encode, "link"));
        let mut ls = opt! {"stroke" => "#999", "strokeOpacity" => 0.6};
        ls.merge(&sub_object(style, "link"));
        let link = opt! {
            "type" => "link",
            "data" => rows_opt(link_rows),
            "encode" => le,
            "style" => ls,
            "labels" => fix_expr(mark.get("linkLabels")),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "link"),
                opt!{"title" => "", "items" => vec![opt!{"field" => "source"}, opt!{"field" => "target"}]},
            ),
            "axis" => false,
            "legend" => false,
        };
        let mut ne =
            opt! {"x" => "x", "y" => "y", "size" => 5.0, "color" => "group", "shape" => "point"};
        ne.merge(&sub_object(encode, "node"));
        if let Some(o) = ne.as_obj_mut() {
            // `nodeKey` 经 subObject 变成 `key`，正好作为图元匹配 key。
            if o.get("key").is_none() {
                o.set("key", Opt::from(key.as_str()));
            }
        }
        let mut label = opt! {"text" => ""};
        label.merge(&sub_object(style, "label"));
        let mut labels = vec![label];
        labels.extend(mark.get("nodeLabels").arr().iter().map(fix_expr));
        let node = opt! {
            "type" => "point",
            "data" => rows_opt(node_rows),
            "encode" => ne,
            "scale" => fix_expr(mark.get("scale")),
            "style" => opt!{"stroke" => "#fff"}.merged(&sub_object(style, "node")),
            "labels" => Opt::Arr(labels),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "node"),
                opt!{"title" => "", "items" => vec![opt!{"field" => key.as_str(), "name" => "key"}]},
            ),
            "axis" => false,
            "legend" => false,
        };
        vec![link, node]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

// ---------------------------------------------------------------------------
// 形状
// ---------------------------------------------------------------------------

/// 三次贝塞尔采样（格坐标）。
fn cubic(
    p0: (f64, f64),
    c1: (f64, f64),
    c2: (f64, f64),
    p1: (f64, f64),
    out: &mut Vec<(f64, f64)>,
) {
    let len = ((p1.0 - p0.0).abs() + (p1.1 - p0.1).abs() * 2.0).max(1.0);
    let steps = ((len * 2.0).ceil() as usize).clamp(4, 256);
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((
            a * p0.0 + b * c1.0 + c * c2.0 + d * p1.0,
            a * p0.1 + b * c1.1 + c * c2.1 + d * p1.1,
        ));
    }
}

/// 二次贝塞尔采样（格坐标）。
fn quadratic(p0: (f64, f64), c: (f64, f64), p1: (f64, f64), out: &mut Vec<(f64, f64)>) {
    let len = ((p1.0 - p0.0).abs() + (p1.1 - p0.1).abs() * 2.0).max(1.0);
    let steps = ((len * 2.0).ceil() as usize).clamp(4, 256);
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1.0 - t;
        out.push((
            u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0,
            u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1,
        ));
    }
}

/// G2 `smooth` 连线：两端水平切线的三次贝塞尔（格坐标）。
pub fn smooth_path(a: (f64, f64), b: (f64, f64)) -> Vec<(f64, f64)> {
    let mx = (a.0 + b.0) / 2.0;
    let mut out = vec![a];
    cubic(a, (mx, a.1), (mx, b.1), b, &mut out);
    out
}

/// G2 `ribbon` 多边形（格坐标）：直角坐标下是桑基图的带子，极坐标下是和弦图穿过圆心的弦带。
/// `norm` 为 p0..p3（p0、p1 在源端，p2、p3 在目标端）。
pub fn ribbon_polygon(
    norm: &[(f64, f64)],
    coord: &crate::coord::Coordinate,
    polar: bool,
) -> Vec<(f64, f64)> {
    let p: Vec<(f64, f64)> = norm.iter().map(|&q| coord.map(q)).collect();
    let mut out = vec![p[0]];
    if polar {
        let (center, _) = coord.center();
        quadratic(p[0], center, p[2], &mut out);
        coord.map_segment(norm[2], norm[3], &mut out);
        quadratic(p[3], center, p[1], &mut out);
        coord.map_segment(norm[1], norm[0], &mut out);
    } else {
        let m02 = (p[0].0 + p[2].0) / 2.0;
        cubic(p[0], (m02, p[0].1), (m02, p[2].1), p[2], &mut out);
        out.push(p[3]);
        let m31 = (p[3].0 + p[1].0) / 2.0;
        cubic(p[3], (m31, p[3].1), (m31, p[1].1), p[1], &mut out);
    }
    out
}

/// G2 `forceGraph` 的布局：d3-force（graphlayout 的移植，与 d3 逐点一致）的 `forceLink` + `forceManyBody` +
/// `forceCenter(0, 0)`（`joint: false` 时换成强度 0.1 的 `forceX(0)` / `forceY(0)`），与 G2 一样停掉计时器后同步跑满
/// `ceil(log(alphaMin) / log(1 − alphaDecay))` = 300 步。`links` 是节点下标对；返回每个节点的原始坐标。
///
/// 示例：`force_positions(2, &[(0, 1)], &{})` -> 两点相距约 30、均值在原点。
fn force_positions(n: usize, links: &[(usize, usize)], layout: &Opt) -> Vec<(f64, f64)> {
    use graphlayout::force::d3::{Axis, D3ForceLayout, Link, ManyBody};
    use graphlayout::{Edge, Graph, Node, Param, Point};
    let joint = layout.get("joint").bool().unwrap_or(true);
    let graph = Graph {
        nodes: vec![Node::default(); n],
        edges: links.iter().map(|&(s, t)| Edge::new(s, t)).collect(),
        clusters: Vec::new(),
    };
    let toward_origin = || Axis {
        target: Param::Const(0.0),
        strength: Param::Const(0.1),
    };
    let sim = D3ForceLayout {
        center: Some(Point::new(0.0, 0.0)),
        center_strength: joint.then_some(1.0),
        link: Some(Link {
            distance: Param::Const(layout.get("linkDistance").num().unwrap_or(30.0)),
            strength: layout
                .get("linkStrength")
                .num()
                .map_or(Param::Default, Param::Const),
            iterations: 1,
        }),
        many_body: Some(ManyBody {
            strength: Param::Const(layout.get("nodeStrength").num().unwrap_or(-30.0)),
            ..ManyBody::default()
        }),
        x: (!joint).then(toward_origin),
        y: (!joint).then(toward_origin),
        ..D3ForceLayout::default()
    };
    sim.simulate(&graph, sim.ticks())
        .map(|pos| pos.into_iter().map(|p| (p.x, p.y)).collect())
        .unwrap_or_else(|_| vec![(0.0, 0.0); n])
}

#[cfg(test)]
#[path = "relation_test.rs"]
mod tests;
