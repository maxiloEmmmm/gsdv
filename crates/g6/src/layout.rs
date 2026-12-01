//! `layout` 选项 → [`NetLayout`]：grid / circular / concentric / radial / dagre / antv-dagre，力导向族与
//! combo-combined（[`crate::force`]），布局数组是流水线；树布局等（后续阶段）降级并警告。

use crate::style::Ctx;
use crate::value::{Datum, id, num, path, text, truthy};
use diagram::diag::WarningKind;
use diagram::network::NetLayout;
use graphlayout::{
    CircularLayout, ConcentricLayout, Direction, GridLayout, LayeredLayout, Order, RadialLayout,
    RadialSort, SortKey,
};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// 后续阶段才支持的布局：(名字, 用什么代替)。
const LATER: &[(&str, &str)] = &[("random", "grid")];

/// 布局需要的上下文：画布尺寸、节点数据、id → 下标、边数据、初始坐标与节点尺寸。
#[derive(Clone, Copy)]
pub struct LayoutInput<'a> {
    /// 画布宽（px）。
    pub width: f64,
    /// 画布高。
    pub height: f64,
    /// 节点数据（顺序同模型里的节点）。
    pub nodes: &'a [&'a Value],
    /// 节点 id → 下标。
    pub index: &'a HashMap<String, usize>,
    /// 有节点给了坐标。
    pub has_positions: bool,
    /// 布局图的边（两端都是节点）：(边数据, 起点下标, 终点下标)，顺序同布局图。
    pub edges: &'a [(&'a Value, usize, usize)],
    /// 每个节点数据里的坐标（中心，px）。
    pub positions: &'a [Option<(f64, f64)>],
    /// 每个节点的尺寸（长边，px）。
    pub sizes: &'a [f64],
}

/// 取数值选项。示例：`{"nodeSpacing": 10}`、`"nodeSpacing"` -> `Some(10)`。
pub(crate) fn f(o: &Map<String, Value>, k: &str) -> Option<f64> {
    // 布局选项都是像素量级：限在 ±1e6 以内，极端值不会把坐标推到无穷。
    o.get(k).and_then(num).map(|v| v.clamp(-1.0e6, 1.0e6))
}

/// 点选项 `[x, y]`。示例：`[100, 50]` -> `Point(100, 50)`。
pub(crate) fn pt(o: &Map<String, Value>, k: &str) -> Option<graphlayout::Point> {
    match o.get(k)? {
        Value::Array(a) => Some(graphlayout::Point::new(
            a.first().and_then(num)?,
            a.get(1).and_then(num)?,
        )),
        _ => None,
    }
}

/// 节点尺寸选项（数字或 `[w, h]`；回调不支持）。示例：`[40, 20]` -> `(40, 20)`。
fn node_size(o: &Map<String, Value>) -> Option<(f64, f64)> {
    crate::value::size(o.get("nodeSize")?)
}

/// 每个节点的排序键：`sortBy` 是字段名（取 `data.<字段>`，再试顶层）或表达式。
///
/// 示例：`"cluster"` -> 每个节点的 `data.cluster`；`{"expr": "d.data.v"}` -> 表达式的值。
fn keys(ctx: &mut Ctx, inp: &LayoutInput, sort: &Value) -> Vec<SortKey> {
    inp.nodes
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let v = match sort {
                Value::String(s) => path(d, &format!("data.{s}"))
                    .or_else(|| path(d, s))
                    .cloned(),
                other => ctx
                    .eval
                    .value(other, &Datum { json: d, index: i }, "layout.sortBy"),
            };
            match v {
                Some(v) => match num(&v) {
                    Some(n) => SortKey::Num(n),
                    None => SortKey::Str(text(&v).unwrap_or_default()),
                },
                None => SortKey::Str(String::new()),
            }
        })
        .collect()
}

/// 解析 `layout`。没有布局时：有坐标用预设，没有坐标退回网格（警告）。
///
/// 示例：`{"type": "circular", "radius": 200}` -> `NetLayout::Circular(半径 200)`；
/// `[{"type": "mds"}, {"type": "force"}]` -> 流水线（MDS 的结果当 force 的初值）。
pub fn layout(ctx: &mut Ctx, opt: Option<&Value>, inp: &LayoutInput) -> NetLayout {
    let opt = match opt {
        // 流水线（G6 的布局数组）：依次运行，后一个以前一个的结果为初值；最多 8 步，不嵌套。
        Some(Value::Array(a)) if a.len() > 1 => {
            let steps: Vec<NetLayout> = a
                .iter()
                .take(8)
                .map(|s| match s {
                    Value::Array(_) => NetLayout::Preset,
                    s => layout(ctx, Some(s), inp),
                })
                .collect();
            return NetLayout::Pipeline(steps);
        }
        Some(Value::Array(a)) => a.first(),
        other => other,
    };
    let Some(Value::Object(o)) = opt else {
        if inp.has_positions {
            return NetLayout::Preset;
        }
        if !inp.nodes.is_empty() {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                "no layout and no node positions: nodes are placed on a grid",
            );
        }
        return grid(ctx, &Map::new(), inp);
    };
    let ty = o.get("type").and_then(text).unwrap_or_default();
    match ty.as_str() {
        "grid" => grid(ctx, o, inp),
        "circular" => circular(ctx, o, inp),
        "concentric" => concentric(ctx, o, inp),
        "radial" => radial(ctx, o, inp),
        "dagre" => dagre(ctx, o, false),
        "antv-dagre" => dagre(ctx, o, true),
        "force" | "gforce" => crate::force::force(ctx, o, inp),
        "d3-force" => crate::force::d3(ctx, o, inp, false),
        "d3-force-3d" => crate::force::d3(ctx, o, inp, true),
        "fruchterman" | "fruchterman-gpu" => crate::force::fruchterman(ctx, o, inp),
        "force-atlas2" => crate::force::atlas2(ctx, o, inp),
        "mds" => crate::force::mds(o, inp),
        "combo-combined" => crate::force::combined(ctx, o, inp),
        "compact-box" | "dendrogram" | "indented" | "mindmap" => {
            crate::tree::hierarchy(ctx, o, inp, &ty)
        }
        "fishbone" => crate::tree::fishbone(ctx, o, inp),
        "snake" => crate::tree::snake(ctx, o, inp),
        _ => {
            let fallback = LATER
                .iter()
                .find(|(n, _)| *n == ty)
                .map(|(_, f)| *f)
                .unwrap_or(if inp.has_positions { "preset" } else { "grid" });
            ctx.eval.warnings.push_at(
                WarningKind::Degraded,
                "/layout".to_string(),
                format!("layout `{ty}` is not supported yet; drawn with `{fallback}`"),
            );
            let empty = Map::new();
            match fallback {
                "radial" => radial(ctx, &empty, inp),
                "dagre" => dagre(ctx, &empty, false),
                "preset" => NetLayout::Preset,
                _ => grid(ctx, &empty, inp),
            }
        }
    }
}

/// 网格（G6 `grid`）。示例：`{rows: 2}` -> 两行。
fn grid(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = GridLayout::default();
    let order = match o.get("sortBy") {
        None | Some(Value::Null) => Order::Degree,
        Some(Value::String(s)) if s == "degree" => Order::Degree,
        Some(Value::String(s)) if s == "id" => Order::Keys(
            inp.nodes
                .iter()
                .map(|n| {
                    let i = n.get("id").and_then(id).unwrap_or_default();
                    match n.get("id") {
                        Some(Value::Number(x)) => SortKey::Num(x.as_f64().unwrap_or(0.0)),
                        _ => SortKey::Str(i),
                    }
                })
                .collect(),
        ),
        Some(s) => Order::Keys(keys(ctx, inp, s)),
    };
    if o.get("position").is_some() {
        ctx.eval.warnings.push(
            WarningKind::Ignored,
            "grid `position` callback is not supported",
        );
    }
    NetLayout::Grid(GridLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        begin: pt(o, "begin").unwrap_or(d.begin),
        rows: f(o, "rows").filter(|v| *v >= 1.0).map(|v| v as usize),
        cols: f(o, "cols").filter(|v| *v >= 1.0).map(|v| v as usize),
        prevent_overlap: o.get("preventOverlap").is_none_or(truthy),
        condense: o.get("condense").is_some_and(truthy),
        node_size: node_size(o),
        node_spacing: f(o, "nodeSpacing").unwrap_or(10.0),
        order,
        positions: Vec::new(),
    })
}

/// 环形（G6 `circular`）。示例：`{startRadius: 10, endRadius: 300}` -> 螺旋。
fn circular(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = CircularLayout::default();
    let order = match o.get("ordering").and_then(text).as_deref() {
        Some("topology") => Order::Topology { directed: false },
        Some("topology-directed") => Order::Topology { directed: true },
        Some("degree") => Order::DegreeAsc,
        None => Order::Input,
        Some(other) => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("circular ordering `{other}` unknown; using data order"),
            );
            Order::Input
        }
    };
    NetLayout::Circular(CircularLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        radius: f(o, "radius"),
        start_radius: f(o, "startRadius"),
        end_radius: f(o, "endRadius"),
        start_angle: f(o, "startAngle").unwrap_or(d.start_angle),
        end_angle: f(o, "endAngle").unwrap_or(d.end_angle),
        clockwise: o.get("clockwise").is_none_or(truthy),
        divisions: f(o, "divisions")
            .filter(|v| *v >= 1.0)
            .map_or(1, |v| v as usize),
        angle_ratio: f(o, "angleRatio").unwrap_or(1.0),
        node_spacing: f(o, "nodeSpacing"),
        node_size: node_size(o).map(|(w, h)| w.max(h)),
        order,
    })
}

/// 同心圆（G6 `concentric`）。示例：`{sortBy: 'degree'}` -> 按度数分层。
fn concentric(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = ConcentricLayout::default();
    let values = match o.get("sortBy") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s == "degree" => None,
        Some(s) => Some(
            keys(ctx, inp, s)
                .into_iter()
                .map(|k| match k {
                    SortKey::Num(n) => n,
                    SortKey::Str(_) => 0.0,
                })
                .collect(),
        ),
    };
    NetLayout::Concentric(ConcentricLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        values,
        max_level_diff: f(o, "maxLevelDiff"),
        sweep: f(o, "sweep"),
        clockwise: o.get("clockwise").is_none_or(truthy),
        equidistant: o.get("equidistant").is_some_and(truthy),
        prevent_overlap: o.get("preventOverlap").is_some_and(truthy),
        start_angle: f(o, "startAngle").unwrap_or(d.start_angle),
        node_size: node_size(o).map(|(w, h)| w.max(h)),
        node_spacing: f(o, "nodeSpacing").unwrap_or(10.0),
    })
}

/// 径向（G6 `radial`）。示例：`{focusNode: 'a', unitRadius: 80}` -> a 在圆心，每圈 80px。
fn radial(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = RadialLayout::default();
    let focus = match o.get("focusNode") {
        Some(Value::Object(n)) => n.get("id").and_then(id),
        Some(v) => id(v),
        None => None,
    };
    let focus_index = match focus {
        Some(f) => inp.index.get(&f).copied().unwrap_or_else(|| {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("radial focusNode `{f}` not found; using the first node"),
            );
            0
        }),
        None => 0,
    };
    let sort = match o.get("sortBy") {
        None | Some(Value::Null) => RadialSort::None,
        Some(Value::String(s)) if s == "data" => RadialSort::Data,
        Some(s) => RadialSort::Keys(keys(ctx, inp, s)),
    };
    if o.get("strictRadial").is_some_and(|v| !truthy(v)) {
        ctx.eval.warnings.push(
            WarningKind::Degraded,
            "radial `strictRadial: false` is not supported; nodes stay on their circles",
        );
    }
    NetLayout::Radial(RadialLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        focus: focus_index,
        unit_radius: f(o, "unitRadius"),
        link_distance: f(o, "linkDistance").unwrap_or(d.link_distance),
        max_iteration: f(o, "maxIteration")
            .map_or(d.max_iteration, |v| v.clamp(0.0, 10_000.0) as usize),
        prevent_overlap: o.get("preventOverlap").is_some_and(truthy),
        node_size: node_size(o).map(|(w, h)| w.max(h)),
        node_spacing: f(o, "nodeSpacing").unwrap_or(0.0),
        sort,
        sort_strength: f(o, "sortStrength").unwrap_or(d.sort_strength),
    })
}

/// 分层（G6 `dagre` / `antv-dagre`）。示例：`{rankdir: 'LR', nodesep: 20}` -> 左到右，同层间距 20。
fn dagre(ctx: &mut Ctx, o: &Map<String, Value>, antv: bool) -> NetLayout {
    let d = LayeredLayout::default();
    let nodesep = f(o, "nodesep").unwrap_or(d.node_sep).clamp(0.0, 10_000.0);
    let ranksep = f(o, "ranksep").unwrap_or(d.rank_sep).clamp(0.0, 10_000.0);
    let direction = match o
        .get("rankdir")
        .and_then(text)
        .as_deref()
        .map(str::to_ascii_uppercase)
        .as_deref()
    {
        Some("LR") => Direction::LR,
        Some("RL") => Direction::RL,
        Some("BT") => Direction::BT,
        _ => Direction::TB,
    };
    for k in [
        "align",
        "ranker",
        "nodeOrder",
        "radial",
        "focusNode",
        "preset",
    ] {
        if o.get(k).is_some_and(truthy) {
            ctx.eval.warnings.push(
                WarningKind::Ignored,
                format!("dagre option `{k}` is not supported; ignored"),
            );
        }
    }
    // antv-dagre（@antv/layout）把节点宽高各加 2 × 横 / 纵间距再交给 dagre，层间距在默认的
    // `edgeLabelSpace: true` 下为 0；横纵间距在 LR / RL 时对调。plain `dagre` 是标准 dagre。
    let horizontal = matches!(direction, Direction::LR | Direction::RL);
    let label_space = o.get("edgeLabelSpace").is_none_or(truthy);
    let (node_pad, rank_sep) = if antv {
        let pad = if horizontal {
            (ranksep, nodesep)
        } else {
            (nodesep, ranksep)
        };
        (pad, if label_space { 0.0 } else { 50.0 })
    } else {
        ((0.0, 0.0), ranksep)
    };
    NetLayout::Dagre {
        layered: LayeredLayout {
            direction,
            node_sep: nodesep,
            rank_sep,
            max_nodes: d.max_nodes,
        },
        control_points: o.get("controlPoints").is_some_and(truthy),
        node_pad,
    }
}
