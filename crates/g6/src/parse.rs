//! 入口：G6 options JSON → [`Parsed`]（`Diagram::Network`）。

use crate::color;
use crate::combo::{ComboParts, combo};
use crate::edge::edge;
use crate::layout::{LayoutInput, layout};
use crate::limits::Limits;
use crate::node::node;
use crate::style::Ctx;
use crate::theme::{DARK, Kind, LIGHT};
use crate::value::{Datum, Eval, id, num, sides, text, truthy};
use crate::warn::Warnings;
use diagram::config::Config;
use diagram::diag::{Error, WarningKind};
use diagram::network::{
    Canvas, End, LabelTurn, NetCombo, NetEdge, NetLabel, NetNode, Network, Placement,
};
use diagram::{Diagram, Parsed};
use serde_json::Value;
use std::collections::HashMap;

/// 顶层选项里与绘制无关、安静忽略的键（运行时、渲染器、视口初始状态）。
const SILENT: &[&str] = &[
    "container",
    "renderer",
    "devicePixelRatio",
    "cursor",
    "autoResize",
    "zoom",
    "zoomRange",
    "x",
    "y",
    "rotation",
    "optimize",
    "id",
    "className",
];

/// `transforms` 里的 `place-radial-labels`（字符串或 `{type, offset}`）→ (偏移 px（G6 默认 5，限在 ±1000）,
/// 是否还有别的变换)；没有它时 `None`。
///
/// 示例：`["place-radial-labels"]` -> `Some((5, false))`；`[{type: "place-radial-labels", offset: 8}, "x"]` ->
/// `Some((8, true))`；`["map-node-size"]` -> `None`。
fn radial_labels(v: &Value) -> Option<(f64, bool)> {
    let items = v.as_array()?;
    let ty = |it: &Value| match it {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("type").and_then(Value::as_str).map(String::from),
        _ => None,
    };
    let hit = items
        .iter()
        .find(|it| ty(it).as_deref() == Some("place-radial-labels"))?;
    let offset = hit
        .get("offset")
        .and_then(crate::value::num)
        .filter(|x| x.is_finite())
        .map_or(5.0, |x| x.clamp(-1_000.0, 1_000.0));
    let rest = items
        .iter()
        .any(|it| ty(it).as_deref() != Some("place-radial-labels"));
    Some((offset, rest))
}

/// 选项键写进 JSON 指针（RFC 6901：`~` → `~0`，`/` → `~1`）。示例：`a/b` -> `a~1b`。
pub(crate) fn pointer_key(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}

/// 用默认上限解析。示例：见 crate 文档。
pub fn parse(src: &str) -> Result<Parsed, Error> {
    parse_with(src, &Limits::default())
}

/// 解析 G6 options JSON。
///
/// 示例：`{"data":{"nodes":[{"id":"a","style":{"x":0,"y":0}}]}}` -> 一个节点、预设坐标、没有警告。
pub fn parse_with(src: &str, limits: &Limits) -> Result<Parsed, Error> {
    parse_state(src, limits, &Overrides::default())
}

/// 交互状态对解析的覆盖（`collapse-expand`）：元素 id → 是否折叠，优先于数据里的 `collapsed`。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overrides {
    /// combo / 树节点的折叠覆盖。
    pub collapsed: HashMap<String, bool>,
    /// options 没写 `theme` 时用暗色主题（宿主的界面是深色：终端、深色模式的 GUI）；写了时以 options 为准。
    pub default_dark: bool,
}

/// 带交互覆盖解析：折叠的 combo 画成节点；折叠的树节点（数据 `style.collapsed` 或覆盖）的后代不画。
///
/// 示例：树 `a → b → c`、覆盖 `{a: true}` -> 只剩节点 `a`、没有边。
pub fn parse_state(src: &str, limits: &Limits, overrides: &Overrides) -> Result<Parsed, Error> {
    if src.len() > limits.max_source_bytes {
        return Err(Error::at(
            0,
            0,
            format!(
                "G6 options are {} bytes, more than the {} byte limit",
                src.len(),
                limits.max_source_bytes
            ),
        ));
    }
    let root: Value = serde_json::from_str(src).map_err(|e| {
        // serde 的说明末尾自带 "at line L column C"；位置已经在诊断的行列里，去掉重复的。
        let text = e.to_string();
        let message = text
            .rsplit_once(" at line ")
            .map_or(text.as_str(), |(m, _)| m);
        Error::at(e.line(), e.column(), format!("invalid JSON: {message}"))
    })?;
    let Value::Object(top) = &root else {
        return Err(Error::at(1, 1, "G6 options must be a JSON object"));
    };
    let mut warnings = Warnings::default();
    // 过渡选项（图级与元素级 `animation`）：与元素数据无关，先解析。
    let motion = crate::animation::motion(top, &mut warnings).map(std::sync::Arc::new);
    for k in top.keys() {
        let known = matches!(
            k.as_str(),
            "data"
                | "node"
                | "edge"
                | "combo"
                | "layout"
                | "width"
                | "height"
                | "autoFit"
                | "padding"
                | "theme"
                | "background"
                | "animation"
        );
        if known || SILENT.contains(&k.as_str()) || k.starts_with("__") {
            continue;
        }
        // `transforms` 里只有 `place-radial-labels` 是静态可画的（见 [`radial_labels`]），其余才警告。
        if k == "transforms" {
            if radial_labels(&top[k]).is_none_or(|(_, rest)| rest) {
                warnings.push(
                    WarningKind::Ignored,
                    "`transforms` other than `place-radial-labels` are not supported; ignored",
                );
            }
        } else if k == "behaviors" || k == "plugins" {
            // 交互式宿主（gsdv 的预览、终端）支持的行为与插件不警告，只报不支持的项（[`crate::interaction`]）。
            if !top[k].is_array() {
                warnings.push(
                    WarningKind::Unknown,
                    format!("`{k}` must be an array; ignored"),
                );
            }
        } else {
            warnings.push_at(
                WarningKind::Unknown,
                format!("/{}", pointer_key(k)),
                format!("unknown option `{k}`; ignored"),
            );
        }
    }
    // 不支持的行为 / 插件：指向列表里的那一项。
    let unsupported = crate::interaction::of(top).unsupported;
    for (list, what) in [("behaviors", "behavior"), ("plugins", "plugin")] {
        let Some(Value::Array(items)) = top.get(list) else {
            continue;
        };
        for (i, item) in items.iter().enumerate() {
            let ty = match item {
                Value::String(s) => Some(s.as_str()),
                Value::Object(o) => o.get("type").and_then(Value::as_str),
                _ => None,
            };
            if let Some(ty) = ty {
                let name = format!("{what} `{ty}`");
                if unsupported.contains(&name) {
                    warnings.push_at(
                        WarningKind::Ignored,
                        format!("/{list}/{i}"),
                        format!("{name} is not supported; ignored"),
                    );
                }
            }
        }
    }
    // minimap：缩略图画元素的主图形（`shape: "key"`）；别的图形与 `filter`（JS 回调）画不出来。
    if let Some(Value::Array(items)) = top.get("plugins") {
        for (i, item) in items.iter().enumerate() {
            let Value::Object(o) = item else { continue };
            if o.get("type").and_then(Value::as_str) != Some("minimap") {
                continue;
            }
            if o.contains_key("filter") {
                warnings.push_at(
                    WarningKind::Ignored,
                    format!("/plugins/{i}/filter"),
                    "minimap `filter` is not supported; every element is shown",
                );
            }
            if o.get("shape").is_some_and(|s| s.as_str() != Some("key")) {
                warnings.push_at(
                    WarningKind::Ignored,
                    format!("/plugins/{i}/shape"),
                    "minimap `shape` other than `key` is not supported; using `key`",
                );
            }
        }
    }
    let theme = match top.get("theme") {
        Some(Value::String(t)) if t == "dark" => &DARK,
        Some(Value::String(t)) if t == "light" => &LIGHT,
        None | Some(Value::Null) if overrides.default_dark => &DARK,
        None | Some(Value::Null) => &LIGHT,
        Some(other) => {
            warnings.push(
                WarningKind::Degraded,
                format!("theme {other} is not supported; using light"),
            );
            &LIGHT
        }
    };
    let bg = top
        .get("background")
        .and_then(text)
        .and_then(|s| color::parse(&s))
        .map(|(c, _)| c)
        .or_else(|| color::parse(theme.bg).map(|(c, _)| c))
        .unwrap_or(vizshape::style::Rgb(255, 255, 255));
    let canvas = Canvas {
        width: top
            .get("width")
            .and_then(num)
            .filter(|v| *v > 0.0)
            .unwrap_or(640.0)
            .min(100_000.0),
        height: top
            .get("height")
            .and_then(num)
            .filter(|v| *v > 0.0)
            .unwrap_or(480.0)
            .min(100_000.0),
        padding: top.get("padding").and_then(sides).unwrap_or([8.0; 4]),
        auto_fit: top.get("autoFit").is_some_and(truthy),
    };

    // 树数据（`{id, children}`）按 G6 `treeToGraphData` 展开成节点与边。
    let tree = top
        .get("data")
        .and_then(|d| crate::tree_data::tree_to_graph(d, limits.max_nodes));
    let data = tree.as_ref().or(top.get("data"));
    let list = |k: &str, w: &mut Warnings| -> Vec<Value> {
        match data.and_then(|d| d.get(k)) {
            Some(Value::Array(a)) => a.clone(),
            None | Some(Value::Null) => Vec::new(),
            Some(_) => {
                w.push(
                    WarningKind::Unknown,
                    format!("data.{k} must be an array; ignored"),
                );
                Vec::new()
            }
        }
    };
    if data.is_some_and(|d| !d.is_object()) {
        warnings.push(
            WarningKind::Unknown,
            "data must be an object with nodes / edges / combos",
        );
    }
    let node_data = list("nodes", &mut warnings);
    let edge_data = list("edges", &mut warnings);
    let combo_data = list("combos", &mut warnings);
    for (what, n, max) in [
        ("nodes", node_data.len(), limits.max_nodes),
        ("edges", edge_data.len(), limits.max_edges),
        ("combos", combo_data.len(), limits.max_combos),
    ] {
        if n > max {
            return Err(Error::at(
                0,
                0,
                format!("{n} {what}, more than the limit of {max}"),
            ));
        }
    }

    let mut ctx = Ctx {
        theme,
        bg,
        options: &root,
        eval: Eval::new(&mut warnings, limits.max_evaluations),
    };

    // combo：id → 下标，父链（断环、限深）。
    let mut combo_index: HashMap<String, usize> = HashMap::new();
    let mut combos: Vec<NetCombo> = Vec::new();
    let mut combo_json: Vec<&Value> = Vec::new();
    let mut combo_parts: Vec<ComboParts> = Vec::new();
    for (i, d) in combo_data.iter().enumerate() {
        let Some(cid) = d.get("id").and_then(id) else {
            ctx.eval.warnings.push_at(
                WarningKind::Unknown,
                format!("/data/combos/{i}"),
                "combo without `id`; skipped",
            );
            continue;
        };
        if combo_index.contains_key(&cid) {
            ctx.eval.warnings.push_at(
                WarningKind::Unknown,
                format!("/data/combos/{i}/id"),
                format!("duplicate combo id `{cid}`; skipped"),
            );
            continue;
        }
        let mut parts = combo(
            &mut ctx,
            &Datum { json: d, index: i },
            limits.max_label_chars,
        );
        parts.combo.id = cid.clone();
        // 交互式折叠 / 展开（宿主的覆盖）优先于数据里的 `collapsed`。
        if let Some(&v) = overrides.collapsed.get(&cid) {
            parts.collapsed = v;
        }
        combo_index.insert(cid, combos.len());
        combos.push(parts.combo.clone());
        combo_parts.push(parts);
        combo_json.push(d);
    }
    for (ci, d) in combo_json.iter().enumerate() {
        let parent = d.get("combo").and_then(id);
        if let Some(p) = parent {
            match combo_index.get(&p) {
                Some(&pi) if pi != ci => combos[ci].parent = Some(pi),
                _ => ctx.eval.warnings.push(
                    WarningKind::Unknown,
                    format!(
                        "combo `{}` refers to a missing parent combo `{p}`; drawn at top level",
                        combos[ci].id
                    ),
                ),
            }
        }
    }
    // 断开成环或过深的父链。
    for ci in 0..combos.len() {
        let mut seen = 0;
        let mut p = combos[ci].parent;
        while let Some(q) = p {
            seen += 1;
            if q == ci || seen > limits.max_depth {
                ctx.eval.warnings.push(
                    WarningKind::Degraded,
                    format!(
                        "combo `{}` nests in a cycle or deeper than {} levels; detached",
                        combos[ci].id, limits.max_depth
                    ),
                );
                combos[ci].parent = None;
                break;
            }
            p = combos[q].parent;
        }
    }

    // 折叠：每个 combo 最外层的折叠祖先（含自己）。折叠的 combo 画成一个节点，它的后代都不画，
    // 连到后代的边改连到这个节点（G6 的折叠效果；交互式展开 / 折叠在 P4）。
    let folded_root: Vec<Option<usize>> = (0..combos.len())
        .map(|c| {
            let (mut out, mut p, mut steps) = (None, Some(c), 0);
            while let Some(q) = p {
                if combo_parts[q].collapsed {
                    out = Some(q);
                }
                p = combos[q].parent;
                steps += 1;
                if steps > combos.len() {
                    break;
                }
            }
            out
        })
        .collect();
    // 被折叠藏起来的节点 id → 折叠它的 combo。
    let mut hidden_in: HashMap<String, usize> = HashMap::new();

    // 节点。
    let node_palette = ctx.palette(Kind::Node, &node_data);
    let mut node_index: HashMap<String, usize> = HashMap::new();
    let mut nodes: Vec<NetNode> = Vec::new();
    let mut node_json: Vec<&Value> = Vec::new();
    for (i, d) in node_data.iter().enumerate() {
        let nid = match d.get("id").and_then(id) {
            Some(n) => n,
            None => {
                ctx.eval.warnings.push_at(
                    WarningKind::Unknown,
                    format!("/data/nodes/{i}"),
                    "node without `id`; skipped",
                );
                continue;
            }
        };
        if node_index.contains_key(&nid) {
            ctx.eval.warnings.push_at(
                WarningKind::Unknown,
                format!("/data/nodes/{i}/id"),
                format!("duplicate node id `{nid}`; skipped"),
            );
            continue;
        }
        if d.get("style")
            .and_then(|s| s.get("visibility"))
            .and_then(text)
            .as_deref()
            == Some("hidden")
        {
            continue;
        }
        let mut n = node(
            &mut ctx,
            &Datum { json: d, index: i },
            node_palette[i].as_deref(),
            limits.max_label_chars,
        );
        n.id = nid.clone();
        if let Some(c) = d.get("combo").and_then(id) {
            match combo_index.get(&c) {
                Some(&ci) => n.combo = Some(ci),
                None => ctx.eval.warnings.push(
                    WarningKind::Unknown,
                    format!("node `{nid}` refers to a missing combo `{c}`; drawn outside"),
                ),
            }
        }
        if let Some(f) = n.combo.and_then(|c| folded_root[c]) {
            hidden_in.insert(nid, f);
            continue;
        }
        node_index.insert(nid, nodes.len());
        nodes.push(n);
        node_json.push(d);
    }

    // 折叠的 combo（最外层的）与空 combo 画成节点，放在父 combo 里。
    let mut combo_node: Vec<Option<usize>> = vec![None; combos.len()];
    let has_nodes: Vec<bool> = {
        let mut v = vec![false; combos.len()];
        for n in &nodes {
            if let Some(c) = n.combo {
                v[c] = true;
            }
        }
        v
    };
    let has_children: Vec<bool> = {
        let mut v = vec![false; combos.len()];
        for c in &combos {
            if let Some(p) = c.parent {
                v[p] = true;
            }
        }
        v
    };
    for c in 0..combos.len() {
        let folded = folded_root[c] == Some(c);
        let empty = folded_root[c].is_none() && !has_nodes[c] && !has_children[c];
        if !(folded || empty) {
            continue;
        }
        let parts = &combo_parts[c];
        let mut n = if folded {
            parts.folded.clone()
        } else {
            parts.empty.clone()
        };
        n.id = combos[c].id.clone();
        n.combo = combos[c].parent;
        if folded && let Some(kind) = &parts.marker {
            let count = marker_count(kind, c, &combos, &node_data, &combo_index);
            n.icon = count.map(|k| NetLabel {
                text: k.to_string(),
                placement: Placement::Center,
                offset: (0.0, 0.0),
                font_size: parts.marker_style.1,
                bold: false,
                color: parts.marker_style.0,
                background: false,
                wrap: None,
                turn: LabelTurn::None,
            });
        }
        if folded {
            // 与 G6 `getComboPosition` 一致：被折叠的节点有坐标时放在它们的平均位置，否则用 combo 自己的坐标。
            let (mut sx, mut sy, mut k) = (0.0, 0.0, 0.0);
            for (d, f) in node_data.iter().filter_map(|d| {
                let nid = d.get("id").and_then(id)?;
                Some((d, *hidden_in.get(&nid)?))
            }) {
                let style = d.get("style");
                if f == c
                    && let (Some(x), Some(y)) = (
                        style.and_then(|s| s.get("x")).and_then(num),
                        style.and_then(|s| s.get("y")).and_then(num),
                    )
                {
                    sx += x;
                    sy += y;
                    k += 1.0;
                }
            }
            if k > 0.0 {
                n.position = Some((sx / k, sy / k));
            }
        }
        combo_node[c] = Some(nodes.len());
        node_index.entry(n.id.clone()).or_insert(nodes.len());
        nodes.push(n);
        node_json.push(combo_json[c]);
    }
    // 边的一端：节点、被折叠的节点（改连到折叠它的 combo 节点）、画成节点的 combo，或展开的 combo。
    let resolve = |key: &str| -> Option<End> {
        if let Some(&c) = combo_index.get(key) {
            return Some(match folded_root[c].or(combo_node[c].map(|_| c)) {
                Some(f) => End::Node(combo_node[f]?),
                None => End::Combo(c),
            });
        }
        if let Some(&n) = node_index.get(key) {
            return Some(End::Node(n));
        }
        hidden_in
            .get(key)
            .and_then(|&f| combo_node[f])
            .map(End::Node)
    };

    // 边。id 按整个数据数组分配（过滤与折叠之前），折叠 / 展开后同一条边的 id 不变。
    let edge_keys = crate::edge_key::edge_keys(&edge_data);
    let edge_palette = ctx.palette(Kind::Edge, &edge_data);
    let mut edges: Vec<NetEdge> = Vec::new();
    let mut edge_json: Vec<&Value> = Vec::new();
    for (i, d) in edge_data.iter().enumerate() {
        let (Some(s), Some(t)) = (d.get("source").and_then(id), d.get("target").and_then(id))
        else {
            ctx.eval.warnings.push_at(
                WarningKind::Unknown,
                format!("/data/edges/{i}"),
                "edge without source / target; skipped",
            );
            continue;
        };
        let (Some(se), Some(te)) = (resolve(&s), resolve(&t)) else {
            let end = if resolve(&s).is_none() {
                "source"
            } else {
                "target"
            };
            ctx.eval.warnings.push_at(
                WarningKind::Unknown,
                format!("/data/edges/{i}/{end}"),
                "edge refers to a missing node; skipped",
            );
            continue;
        };
        // 两端都在同一个折叠的 combo 里：G6 不画（折叠后是 combo 内部的边）。
        if se == te && s != t {
            continue;
        }
        if d.get("style")
            .and_then(|s| s.get("visibility"))
            .and_then(text)
            .as_deref()
            == Some("hidden")
        {
            continue;
        }
        let (mut e, [sp, tp]) = edge(
            &mut ctx,
            &Datum { json: d, index: i },
            edge_palette[i].as_deref(),
            limits.max_label_chars,
        );
        // 连接桩：按名字找节点上的桩（找不到时与没指定一样，取最近的桩）。
        let port = |end: End, key: Option<String>| match (end, key) {
            (End::Node(n), Some(k)) => nodes[n].ports.iter().position(|p| p.key == k),
            _ => None,
        };
        e.source_port = port(se, sp);
        e.target_port = port(te, tp);
        e.source = se;
        e.target = te;
        e.id = edge_keys[i].clone();
        edges.push(e);
        edge_json.push(d);
    }

    let folded_trees = fold_trees(
        &mut Graph {
            nodes: &mut nodes,
            node_json: &mut node_json,
            node_index: &mut node_index,
            edges: &mut edges,
            edge_json: &mut edge_json,
        },
        &combo_index,
        overrides,
    );
    let has_positions = nodes.iter().any(|n| n.position.is_some());
    // 布局图只含两端都是节点的边（连到展开的 combo 的边不参与布局，与 G6 一致）。
    let layout_edges: Vec<(&Value, usize, usize)> = edges
        .iter()
        .zip(&edge_json)
        .filter_map(|(e, d)| match (e.source, e.target) {
            (End::Node(s), End::Node(t)) => Some((*d, s, t)),
            _ => None,
        })
        .collect();
    let positions: Vec<Option<(f64, f64)>> = nodes.iter().map(|n| n.position).collect();
    let sizes: Vec<f64> = nodes.iter().map(|n| n.size.0.max(n.size.1)).collect();
    let input = LayoutInput {
        width: canvas.width,
        height: canvas.height,
        nodes: &node_json,
        index: &node_index,
        has_positions,
        edges: &layout_edges,
        positions: &positions,
        sizes: &sizes,
    };
    let net_layout = layout(&mut ctx, top.get("layout"), &input);
    // `place-radial-labels`：节点标签沿径向排（根节点在布局里决定，那里跳过它）。
    if let Some((offset, _)) = top.get("transforms").and_then(radial_labels) {
        for l in nodes.iter_mut().filter_map(|n| n.label.as_mut()) {
            l.turn = LabelTurn::Radial { offset };
        }
    }
    let plugins = crate::plugins::plugins(
        &mut ctx,
        top.get("plugins"),
        &crate::plugins::Elements {
            nodes: &nodes,
            node_json: &node_json,
            node_index: &node_index,
            edges: &edges,
            edge_json: &edge_json,
            combos: &combos,
            combo_json: &combo_json,
        },
    );
    // 折叠着、可以展开的节点：画成节点的折叠 combo 与折叠的树节点。
    let folded: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            folded_trees.contains(&n.id)
                || combo_index
                    .get(&n.id)
                    .is_some_and(|&c| folded_root[c] == Some(c))
        })
        .map(|(i, _)| i)
        .collect();
    let net = Network {
        nodes,
        edges,
        combos,
        layout: net_layout,
        canvas,
        dark: theme.dark,
        background: Some(bg),
        plugins: Box::new(plugins),
        folded,
        motion,
    };
    Ok(Parsed {
        diagram: Diagram::Network(net),
        title: None,
        warnings: warnings.into_diagnostics(src),
        config: Config::default(),
    })
}

/// 折叠的 combo 上的数量标记：`child-count` 是数据里直接的子节点与子 combo 数，`descendant-count` 是所有后代，
/// `node-count` 是后代节点数；其他类型（回调）没有标记。
///
/// 示例：combo `a` 含节点 1、2 与 combo `b`（`b` 含节点 3）-> child-count 3、descendant-count 4、node-count 3。
fn marker_count(
    kind: &str,
    c: usize,
    combos: &[NetCombo],
    node_data: &[Value],
    combo_index: &HashMap<String, usize>,
) -> Option<usize> {
    // 是否在 c 之下（`direct` 时只算直接的子元素）。
    let under = |mut p: Option<usize>, direct: bool| {
        let mut steps = 0;
        while let Some(q) = p {
            if q == c {
                return true;
            }
            if direct || steps > combos.len() {
                return false;
            }
            p = combos[q].parent;
            steps += 1;
        }
        false
    };
    let node_parent = |d: &Value| {
        d.get("combo")
            .and_then(id)
            .and_then(|k| combo_index.get(&k).copied())
    };
    let nodes = |direct: bool| {
        node_data
            .iter()
            .filter(|d| under(node_parent(d), direct))
            .count()
    };
    let subs = |direct: bool| combos.iter().filter(|k| under(k.parent, direct)).count();
    match kind {
        "child-count" => Some(nodes(true) + subs(true)),
        "descendant-count" => Some(nodes(false) + subs(false)),
        "node-count" => Some(nodes(false)),
        _ => None,
    }
}

/// 解析中的节点 / 边与它们的原始数据（树折叠要一起过滤、重编号）。
struct Graph<'a, 'v> {
    /// 节点。
    nodes: &'a mut Vec<NetNode>,
    /// 节点的数据。
    node_json: &'a mut Vec<&'v Value>,
    /// 节点 id → 下标。
    node_index: &'a mut HashMap<String, usize>,
    /// 边。
    edges: &'a mut Vec<NetEdge>,
    /// 边的数据。
    edge_json: &'a mut Vec<&'v Value>,
}

/// 按掩码保留（`keep[i]` 为真的第 i 项）。示例：`[a, b, c]`、`[true, false, true]` -> `[a, c]`。
fn retain_mask<T>(v: &mut Vec<T>, keep: &[bool]) {
    let mut i = 0;
    v.retain(|_| {
        i += 1;
        keep.get(i - 1).copied().unwrap_or(true)
    });
}

/// 折叠的树节点（数据 `style.collapsed: true` 或覆盖）：沿 `source → target` 的后代不画，连到它们的边也不画
/// （G6 `collapse-expand` 对树节点的效果；折叠的节点本身照常画）。画成节点的 combo 不算树节点。
///
/// 返回折叠着的树节点 id（宿主据此知道哪些节点双击会展开）。
///
/// 示例：`a → b → c`、`a` 折叠 -> 节点只剩 `a`，两条边都去掉，返回 `["a"]`。
fn fold_trees(
    g: &mut Graph<'_, '_>,
    combo_index: &HashMap<String, usize>,
    overrides: &Overrides,
) -> Vec<String> {
    let n = g.nodes.len();
    let folded: Vec<usize> = (0..n)
        .filter(|&i| {
            let id = &g.nodes[i].id;
            if combo_index.contains_key(id) {
                return false;
            }
            overrides.collapsed.get(id).copied().unwrap_or_else(|| {
                g.node_json[i]
                    .get("style")
                    .and_then(|s| s.get("collapsed"))
                    .is_some_and(truthy)
            })
        })
        .collect();
    if folded.is_empty() {
        return Vec::new();
    }
    let folded_ids: Vec<String> = folded.iter().map(|&i| g.nodes[i].id.clone()).collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in g.edges.iter() {
        if let (End::Node(s), End::Node(t)) = (e.source, e.target)
            && s != t
        {
            children[s].push(t);
        }
    }
    // 每个折叠节点各走一遍后代，不走回它自己（成环的"树"里折叠节点仍可见）。
    let mut hidden = vec![false; n];
    for &f in &folded {
        let mut seen = vec![false; n];
        seen[f] = true;
        let mut stack = children[f].clone();
        while let Some(x) = stack.pop() {
            if seen[x] {
                continue;
            }
            seen[x] = true;
            hidden[x] = true;
            stack.extend(children[x].iter().copied());
        }
        // 折叠标记（有意偏离：G6 默认不画）：节点中间 "+后代数"，否则看不出哪里还有被收起的子树。
        let count = seen.iter().filter(|s| **s).count() - 1;
        if count > 0 && g.nodes[f].icon.is_none() {
            g.nodes[f].icon = Some(NetLabel {
                text: format!("+{count}"),
                placement: Placement::Center,
                offset: (0.0, 0.0),
                font_size: 10.0,
                bold: true,
                color: Some(vizshape::style::Rgb(255, 255, 255)),
                background: false,
                wrap: None,
                turn: LabelTurn::None,
            });
        }
    }
    let mut remap = vec![usize::MAX; n];
    let mut k = 0;
    for i in 0..n {
        if !hidden[i] {
            remap[i] = k;
            k += 1;
        }
    }
    let keep_nodes: Vec<bool> = hidden.iter().map(|h| !h).collect();
    retain_mask(g.nodes, &keep_nodes);
    retain_mask(g.node_json, &keep_nodes);
    g.node_index.retain(|_, v| !hidden[*v]);
    for v in g.node_index.values_mut() {
        *v = remap[*v];
    }
    let keep_edges: Vec<bool> = g
        .edges
        .iter()
        .map(|e| {
            let ok = |end: End| match end {
                End::Node(x) => !hidden[x],
                End::Combo(_) => true,
            };
            ok(e.source) && ok(e.target)
        })
        .collect();
    retain_mask(g.edges, &keep_edges);
    retain_mask(g.edge_json, &keep_edges);
    for e in g.edges.iter_mut() {
        for end in [&mut e.source, &mut e.target] {
            if let End::Node(x) = end {
                *x = remap[*x];
            }
        }
    }
    folded_ids
}
