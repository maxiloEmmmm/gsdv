//! 力导向族与组合布局的选项 → graphlayout 参数：`force`、`d3-force`、`fruchterman`、`force-atlas2`、
//! `mds`、`combo-combined`。回调（`{"expr"}`）按节点 / 边逐个求值成 [`Param::Each`]。

use crate::layout::{LayoutInput, f, pt};
use crate::style::Ctx;
use crate::value::{Datum, Eval, num, path, text, truthy};
use diagram::diag::WarningKind;
use diagram::network::NetLayout;
use graphlayout::combined::Part;
use graphlayout::force::d3::{Axis, Collide, Link, ManyBody};
use graphlayout::force::g6force::Centripetal;
use graphlayout::{
    ComboCombinedLayout, D3ForceLayout, ForceAtlas2Layout, ForceLayout, FruchtermanLayout,
    MdsLayout, Param, Point,
};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// 回调或常数的单个值换成数（尺寸取长边）。示例：`[40, 20]` -> 40；`3` -> 3；`"x"` -> None。
fn scalar(v: &Value) -> Option<f64> {
    crate::value::size(v).map(|(w, h)| w.max(h).clamp(-1.0e6, 1.0e6))
}

/// 逐节点的参数：常数 → [`Param::Const`]，回调 → 每个节点求值（`d` 是节点数据），其余 → 默认。
///
/// 示例：`20` -> `Const(20)`；`{"expr": "d.data.r * 2"}` -> `Each([…])`。
pub(crate) fn node_param(ctx: &mut Ctx, inp: &LayoutInput, v: Option<&Value>, what: &str) -> Param {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(_)) => Param::Default,
        Some(v) if Eval::is_callback(v) => Param::Each(
            inp.nodes
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    ctx.eval
                        .value(v, &Datum { json: d, index: i }, what)
                        .as_ref()
                        .and_then(scalar)
                        .unwrap_or(f64::NAN)
                })
                .collect(),
        ),
        Some(v) => scalar(v).map_or(Param::Default, Param::Const),
    }
}

/// 逐边的参数（下标同布局图的边：两端都是节点的边）。`d3` 为真时回调里的 `d.source` / `d.target`
/// 是节点对象（d3 的 link 回调），否则是 id（G6 force）。
///
/// 示例：`{"expr": "d.source.id == 'a' ? 100 : 30"}`（d3）-> 每条边 100 或 30。
fn edge_param(ctx: &mut Ctx, inp: &LayoutInput, v: Option<&Value>, what: &str, d3: bool) -> Param {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(_)) => Param::Default,
        Some(v) if Eval::is_callback(v) => Param::Each(
            inp.edges
                .iter()
                .enumerate()
                .map(|(k, (e, s, t))| {
                    let datum = if d3 {
                        let mut m = e.as_object().cloned().unwrap_or_default();
                        m.insert(
                            "source".into(),
                            (*inp.nodes.get(*s).unwrap_or(&&Value::Null)).clone(),
                        );
                        m.insert(
                            "target".into(),
                            (*inp.nodes.get(*t).unwrap_or(&&Value::Null)).clone(),
                        );
                        Value::Object(m)
                    } else {
                        (*e).clone()
                    };
                    ctx.eval
                        .value(
                            v,
                            &Datum {
                                json: &datum,
                                index: k,
                            },
                            what,
                        )
                        .as_ref()
                        .and_then(scalar)
                        .unwrap_or(f64::NAN)
                })
                .collect(),
        ),
        Some(v) => scalar(v).map_or(Param::Default, Param::Const),
    }
}

/// 布局的初始位置：数据里的坐标（G6 把 `style.x/y` 交给布局当初值），没有的是 NaN（随机）。
///
/// 示例：节点 0 有 `(10, 20)`、节点 1 没有 -> `[(10,20), (NaN,NaN)]`；都没有 -> `[]`。
fn init(inp: &LayoutInput) -> Vec<Point> {
    if !inp.has_positions {
        return Vec::new();
    }
    inp.positions
        .iter()
        .map(|p| p.map_or(Point::new(f64::NAN, f64::NAN), |(x, y)| Point::new(x, y)))
        .collect()
}

/// 聚类：`nodeClusterBy`（字段名，可带 `node.` 前缀，先找顶层再找 `data.`；或表达式）→ 每个节点的类别号
/// （按首次出现的顺序编号）。示例：`"cluster"`、节点的 `data.cluster` 为 `a, b, a` -> `[0, 1, 0]`。
fn cluster_keys(ctx: &mut Ctx, inp: &LayoutInput, by: &Value) -> Vec<usize> {
    let mut ids: HashMap<String, usize> = HashMap::new();
    inp.nodes
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let v = match by {
                Value::String(s) => {
                    let s = s.strip_prefix("node.").unwrap_or(s);
                    path(d, s)
                        .or_else(|| path(d, &format!("data.{s}")))
                        .cloned()
                }
                other => {
                    ctx.eval
                        .value(other, &Datum { json: d, index: i }, "layout.nodeClusterBy")
                }
            };
            let key = v.as_ref().and_then(text).unwrap_or_default();
            let next = ids.len();
            *ids.entry(key).or_insert(next)
        })
        .collect()
}

/// 不支持的选项：给了就警告。示例：`{"leafCluster": true}` -> 一条"忽略"警告。
pub(crate) fn ignore(ctx: &mut Ctx, o: &Map<String, Value>, layout: &str, keys: &[&str]) {
    for k in keys {
        if o.get(*k).is_some_and(truthy) {
            ctx.eval.warnings.push(
                WarningKind::Ignored,
                format!("{layout} option `{k}` is not supported; ignored"),
            );
        }
    }
}

/// 迭代次数选项（限在 0..=10000）。示例：`{"maxIteration": 300}` -> 300。
fn iterations(o: &Map<String, Value>, k: &str) -> Option<usize> {
    f(o, k).map(|v| v.clamp(0.0, 10_000.0) as usize)
}

/// G6 `force`。示例：`{"linkDistance": 50, "clustering": true, "nodeClusterBy": "cluster"}` ->
/// 边长 50、按 `cluster` 聚类。
pub fn force(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = ForceLayout::default();
    ignore(ctx, o, "force", &["getCenter"]);
    let clusters = match (
        o.get("clustering").is_some_and(truthy),
        o.get("nodeClusterBy"),
    ) {
        (true, Some(by)) => cluster_keys(ctx, inp, by),
        _ => Vec::new(),
    };
    let centripetal = centripetal(ctx, o, inp);
    NetLayout::Force(Box::new(ForceLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        link_distance: edge_param(
            ctx,
            inp,
            o.get("linkDistance"),
            "layout.linkDistance",
            false,
        ),
        node_strength: node_param(ctx, inp, o.get("nodeStrength"), "layout.nodeStrength"),
        edge_strength: edge_param(
            ctx,
            inp,
            o.get("edgeStrength"),
            "layout.edgeStrength",
            false,
        ),
        node_size: node_param(ctx, inp, o.get("nodeSize"), "layout.nodeSize"),
        node_spacing: f(o, "nodeSpacing").unwrap_or(0.0),
        mass: node_param(ctx, inp, o.get("getMass"), "layout.getMass"),
        prevent_overlap: o.get("preventOverlap").is_none_or(truthy),
        collide_strength: f(o, "collideStrength").unwrap_or(d.collide_strength),
        gravity: f(o, "gravity").unwrap_or(d.gravity),
        factor: f(o, "factor").unwrap_or(d.factor),
        coulomb_dis_scale: f(o, "coulombDisScale").unwrap_or(d.coulomb_dis_scale),
        damping: f(o, "damping").unwrap_or(d.damping),
        max_speed: f(o, "maxSpeed").unwrap_or(d.max_speed),
        min_movement: f(o, "minMovement").unwrap_or(d.min_movement),
        interval: f(o, "interval").unwrap_or(d.interval),
        max_iteration: iterations(o, "maxIteration").unwrap_or(d.max_iteration),
        clusters,
        cluster_strength: f(o, "clusterNodeStrength").unwrap_or(d.cluster_strength),
        centripetal,
        init: init(inp),
        seed: d.seed,
    }))
}

/// G6 force 的向心力：`centripetalOptions`（`leaf` / `single` / `others` 是值或回调，`center` 是 `{x, y}`
/// 或 `[x, y]`）与 `leafCluster`（要配 `nodeClusterBy`，G6 没有它时不生效）。都没有时 `None`。
///
/// 示例：`{"leafCluster": true, "nodeClusterBy": "cluster"}` -> 叶子聚类模式；
/// `{"centripetalOptions": {"leaf": 5}}` -> 叶子强度 5、其余默认。
fn centripetal(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> Option<Centripetal> {
    let leaf_cluster = match (
        o.get("leafCluster").is_some_and(truthy),
        o.get("nodeClusterBy"),
    ) {
        (true, Some(by)) => cluster_keys(ctx, inp, by),
        _ => Vec::new(),
    };
    let opts = o.get("centripetalOptions").and_then(Value::as_object);
    if leaf_cluster.is_empty() && opts.is_none() {
        return None;
    }
    let empty = Map::new();
    let c = opts.unwrap_or(&empty);
    let center = match c.get("center") {
        Some(Value::Object(m)) => match (m.get("x").and_then(num), m.get("y").and_then(num)) {
            (Some(x), Some(y)) => Some(Point::new(x, y)),
            _ => None,
        },
        Some(Value::Array(_)) => pt(c, "center"),
        Some(v) if Eval::is_callback(v) => {
            ctx.eval.warnings.push(
                WarningKind::Ignored,
                "force centripetalOptions.center callback is not supported; using the layout center",
            );
            None
        }
        _ => None,
    };
    Some(Centripetal {
        leaf: node_param(ctx, inp, c.get("leaf"), "layout.centripetalOptions.leaf"),
        single: node_param(
            ctx,
            inp,
            c.get("single"),
            "layout.centripetalOptions.single",
        ),
        others: node_param(
            ctx,
            inp,
            c.get("others"),
            "layout.centripetalOptions.others",
        ),
        center,
        leaf_cluster,
    })
}

/// 子对象选项（`link` / `manyBody` / `collide` / `x` / `y` / `radial`）：`false` -> `Err(())`（关掉），
/// 对象 -> 它，其余 -> 空对象。示例：`{"link": false}`、`"link"` -> `Err(())`。
fn sub<'a>(
    o: &'a Map<String, Value>,
    k: &str,
    empty: &'a Map<String, Value>,
) -> Result<&'a Map<String, Value>, ()> {
    match o.get(k) {
        Some(Value::Bool(false)) => Err(()),
        Some(Value::Object(m)) => Ok(m),
        _ => Ok(empty),
    }
}

/// G6 `d3-force`（`d3-force-3d` 按二维画）。示例：`{"manyBody": {"strength": -30}, "link": {"distance": 20}}`。
pub fn d3(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput, three_d: bool) -> NetLayout {
    let d = D3ForceLayout::default();
    if three_d {
        ctx.eval
            .warnings
            .push(WarningKind::Degraded, "layout `d3-force-3d` is drawn in 2D");
    }
    ignore(ctx, o, "d3-force", &["clustering", "forceSimulation"]);
    let empty = Map::new();
    let (w, h) = (
        f(o, "width").unwrap_or(inp.width),
        f(o, "height").unwrap_or(inp.height),
    );
    // center：G6 传 `{x, y}`；数组也接受。`center: false` 关掉 center 力。
    let center_obj = match o.get("center") {
        Some(Value::Object(m)) => Some(m.clone()),
        _ => None,
    };
    let center = pt(o, "center").or_else(|| {
        let m = center_obj.as_ref()?;
        Some(Point::new(
            m.get("x").and_then(num).unwrap_or(w / 2.0),
            m.get("y").and_then(num).unwrap_or(h / 2.0),
        ))
    });
    let center = match (center, f(o, "centerX"), f(o, "centerY")) {
        (c, None, None) => c,
        (c, x, y) => {
            let base = c.unwrap_or(Point::new(w / 2.0, h / 2.0));
            Some(Point::new(x.unwrap_or(base.x), y.unwrap_or(base.y)))
        }
    };
    let center_strength = if matches!(o.get("center"), Some(Value::Bool(false))) {
        None
    } else {
        Some(
            f(o, "centerStrength")
                .or_else(|| {
                    center_obj
                        .as_ref()
                        .and_then(|m| m.get("strength"))
                        .and_then(num)
                })
                .unwrap_or(1.0),
        )
    };
    let c = center.unwrap_or(Point::new(w / 2.0, h / 2.0));
    let link = sub(o, "link", &empty).ok().map(|l| Link {
        distance: edge_param(
            ctx,
            inp,
            l.get("distance").or(o.get("linkDistance")),
            "layout.link.distance",
            true,
        ),
        strength: edge_param(
            ctx,
            inp,
            l.get("strength").or(o.get("edgeStrength")),
            "layout.link.strength",
            true,
        ),
        iterations: l
            .get("iterations")
            .or(o.get("edgeIterations"))
            .and_then(num)
            .map_or(1, |v| v.clamp(1.0, 50.0) as usize),
    });
    let many_body = sub(o, "manyBody", &empty).ok().map(|m| {
        let md = ManyBody::default();
        ManyBody {
            strength: match node_param(
                ctx,
                inp,
                o.get("nodeStrength").or(m.get("strength")),
                "layout.manyBody.strength",
            ) {
                Param::Default => md.strength,
                p => p,
            },
            theta: m
                .get("theta")
                .or(o.get("theta"))
                .and_then(num)
                .unwrap_or(md.theta),
            distance_min: m
                .get("distanceMin")
                .or(o.get("distanceMin"))
                .and_then(num)
                .unwrap_or(md.distance_min),
            distance_max: m
                .get("distanceMax")
                .or(o.get("distanceMax"))
                .and_then(num)
                .unwrap_or(md.distance_max),
        }
    });
    // collide：`preventOverlap` 或给了 `collide` 时开；半径默认 (nodeSize + nodeSpacing) / 2。
    let collide_on = o.get("preventOverlap").is_some_and(truthy)
        || matches!(o.get("collide"), Some(v) if !matches!(v, Value::Bool(false) | Value::Null));
    let collide = if collide_on {
        let m = sub(o, "collide", &empty).unwrap_or(&empty);
        let spacing = f(o, "nodeSpacing").unwrap_or(0.0);
        let radius = match m.get("radius") {
            Some(r) => node_param(ctx, inp, Some(r), "layout.collide.radius"),
            None => match node_param(ctx, inp, o.get("nodeSize"), "layout.nodeSize") {
                Param::Default if spacing == 0.0 => Param::Default,
                Param::Default => {
                    Param::Each(inp.sizes.iter().map(|z| (z + spacing) / 2.0).collect())
                }
                Param::Const(z) => Param::Const((z + spacing) / 2.0),
                Param::Each(v) => Param::Each(v.iter().map(|z| (z + spacing) / 2.0).collect()),
            },
        };
        Some(Collide {
            radius,
            strength: m
                .get("strength")
                .or(o.get("collideStrength"))
                .and_then(num)
                .unwrap_or(1.0),
            iterations: m
                .get("iterations")
                .or(o.get("collideIterations"))
                .and_then(num)
                .map_or(1, |v| v.clamp(1.0, 50.0) as usize),
        })
    } else {
        None
    };
    let axis =
        |ctx: &mut Ctx, k: &str, pos_key: &str, strength_key: &str, target_key: &str, def: f64| {
            let given = o
                .get(k)
                .is_some_and(|v| !matches!(v, Value::Bool(false) | Value::Null))
                || o.get(pos_key).is_some()
                || o.get(strength_key).is_some();
            if !given {
                return None;
            }
            let m = sub(o, k, &empty).unwrap_or(&empty);
            let target =
                match node_param(ctx, inp, o.get(pos_key).or(m.get(target_key)), "layout.x") {
                    Param::Default => Param::Const(def),
                    p => p,
                };
            Some(Axis {
                target,
                strength: node_param(
                    ctx,
                    inp,
                    o.get(strength_key).or(m.get("strength")),
                    "layout.strength",
                ),
            })
        };
    let x = axis(ctx, "x", "forceXPosition", "forceXStrength", "x", c.x);
    let y = axis(ctx, "y", "forceYPosition", "forceYStrength", "y", c.y);
    let radial = axis(
        ctx,
        "radial",
        "radialRadius",
        "radialStrength",
        "radius",
        100.0,
    );
    NetLayout::D3Force(Box::new(D3ForceLayout {
        width: w,
        height: h,
        center,
        center_strength,
        link,
        many_body,
        collide,
        x,
        y,
        radial,
        alpha: f(o, "alpha").unwrap_or(d.alpha),
        alpha_min: f(o, "alphaMin").unwrap_or(d.alpha_min),
        alpha_decay: f(o, "alphaDecay").unwrap_or(d.alpha_decay),
        alpha_target: f(o, "alphaTarget").unwrap_or(d.alpha_target),
        velocity_decay: f(o, "velocityDecay").unwrap_or(d.velocity_decay),
        iterations: iterations(o, "iterations"),
        init: init(inp),
        seed: d.seed,
    }))
}

/// G6 `fruchterman`（`fruchterman-gpu` 同样在 CPU 上算）。示例：`{"gravity": 5, "speed": 5}`。
pub fn fruchterman(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = FruchtermanLayout::default();
    let clusters = if o.get("clustering").is_some_and(truthy) {
        let by = o
            .get("nodeClusterBy")
            .cloned()
            .unwrap_or_else(|| Value::String("node.cluster".into()));
        cluster_keys(ctx, inp, &by)
    } else {
        Vec::new()
    };
    NetLayout::Fruchterman(Box::new(FruchtermanLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        max_iteration: iterations(o, "maxIteration").unwrap_or(d.max_iteration),
        gravity: f(o, "gravity").unwrap_or(d.gravity),
        speed: f(o, "speed").unwrap_or(d.speed),
        clusters,
        cluster_gravity: f(o, "clusterGravity").unwrap_or(d.cluster_gravity),
        init: init(inp),
        seed: d.seed,
    }))
}

/// G6 `force-atlas2`。示例：`{"preventOverlap": true, "kr": 20, "center": [250, 250]}`。
pub fn atlas2(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = ForceAtlas2Layout::default();
    let nonzero = |k: &str, def: f64| f(o, k).filter(|v| *v != 0.0).unwrap_or(def);
    NetLayout::Atlas2(Box::new(ForceAtlas2Layout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        kr: nonzero("kr", d.kr),
        kg: nonzero("kg", d.kg),
        ks: f(o, "ks").unwrap_or(d.ks),
        ks_max: f(o, "ksmax").unwrap_or(d.ks_max),
        tao: f(o, "tao").unwrap_or(d.tao),
        linlog: o.get("mode").and_then(text).as_deref() == Some("linlog"),
        dissuade_hubs: o.get("dissuadeHubs").is_some_and(truthy),
        prevent_overlap: o.get("preventOverlap").is_some_and(truthy),
        node_size: node_param(ctx, inp, o.get("nodeSize"), "layout.nodeSize"),
        node_spacing: f(o, "nodeSpacing").unwrap_or(0.0),
        max_iteration: iterations(o, "maxIteration").unwrap_or(0),
        barnes_hut: o.get("barnesHut").map(truthy),
        prune: o.get("prune").map(truthy),
        init: init(inp),
        seed: d.seed,
    }))
}

/// G6 `mds`。示例：`{"linkDistance": 100}` -> 每一跳 100px。
pub fn mds(o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    NetLayout::Mds(MdsLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        link_distance: f(o, "linkDistance").unwrap_or(MdsLayout::default().link_distance),
    })
}

/// 组合布局里一层的布局：解析成 [`NetLayout`] 再换成 [`Part`]；不能用的（分层、树等）退回 `fallback`（警告）。
///
/// 示例：`{"type": "grid"}` -> `Part::Grid`；`{"type": "dagre"}` -> `fallback`。
fn part(ctx: &mut Ctx, v: Option<&Value>, inp: &LayoutInput, fallback: Part) -> Part {
    let Some(v @ Value::Object(_)) = v else {
        if v.is_some_and(Eval::is_callback) || matches!(v, Some(Value::String(_))) {
            ctx.eval.warnings.push(
                WarningKind::Ignored,
                "combo-combined `layout` callbacks are not supported; using the defaults",
            );
        }
        return fallback;
    };
    match crate::layout::layout(ctx, Some(v), inp) {
        NetLayout::Concentric(l) => Part::Concentric(l),
        NetLayout::Force(l) => Part::Force(*l),
        NetLayout::D3Force(l) => Part::D3Force(*l),
        NetLayout::Fruchterman(l) => Part::Fruchterman(*l),
        NetLayout::Atlas2(l) => Part::Atlas2(*l),
        NetLayout::Mds(l) => Part::Mds(l),
        NetLayout::Circular(l) => Part::Circular(l),
        NetLayout::Grid(l) => Part::Grid(l),
        NetLayout::Radial(l) => Part::Radial(l),
        _ => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                "combo-combined supports force-directed, concentric, circular, grid, radial and mds inner layouts; using the default",
            );
            fallback
        }
    }
}

/// G6 `combo-combined`。示例：`{"comboPadding": 10, "comboSpacing": 80}` -> 内层同心圆、外层 force。
pub fn combined(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let d = ComboCombinedLayout::default();
    // 内外层布局的视口同画布；逐节点 / 逐边的回调只对整张图有意义，子层不求值。
    let sub_inp = LayoutInput {
        nodes: &[],
        edges: &[],
        positions: &[],
        sizes: &[],
        has_positions: false,
        ..*inp
    };
    let layout = o.get("layout");
    let inner = part(
        ctx,
        o.get("innerLayout").or(layout),
        &sub_inp,
        d.inner.clone(),
    );
    let outer = part(
        ctx,
        o.get("outerLayout").or(layout),
        &sub_inp,
        d.outer.clone(),
    );
    if o.get("comboPadding").is_some_and(Eval::is_callback)
        || o.get("comboSpacing").is_some_and(Eval::is_callback)
    {
        ctx.eval.warnings.push(
            WarningKind::Ignored,
            "combo-combined comboPadding / comboSpacing callbacks are not supported; using numbers only",
        );
    }
    NetLayout::Combined(Box::new(ComboCombinedLayout {
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        center: pt(o, "center"),
        inner,
        outer,
        node_spacing: f(o, "nodeSpacing").unwrap_or(0.0),
        combo_padding: f(o, "comboPadding"),
        combo_spacing: f(o, "comboSpacing").unwrap_or(0.0),
    }))
}
