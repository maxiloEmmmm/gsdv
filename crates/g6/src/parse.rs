//! 入口：G6 options JSON → [`Parsed`]（`Diagram::Network`）。

use crate::color;
use crate::combo::combo;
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
use diagram::network::{Canvas, NetCombo, NetEdge, NetNode, Network};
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
    "animation",
    "id",
    "className",
];

/// 顶层选项里交互 / 插件类、不画的键（给一条提示）。
const INTERACTIVE: &[&str] = &["behaviors", "plugins", "transforms"];

/// 用默认上限解析。示例：见 crate 文档。
pub fn parse(src: &str) -> Result<Parsed, Error> {
    parse_with(src, &Limits::default())
}

/// 解析 G6 options JSON。
///
/// 示例：`{"data":{"nodes":[{"id":"a","style":{"x":0,"y":0}}]}}` -> 一个节点、预设坐标、没有警告。
pub fn parse_with(src: &str, limits: &Limits) -> Result<Parsed, Error> {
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
    let root: Value = serde_json::from_str(src)
        .map_err(|e| Error::at(e.line(), e.column(), format!("invalid JSON: {e}")))?;
    let Value::Object(top) = &root else {
        return Err(Error::at(1, 1, "G6 options must be a JSON object"));
    };
    let mut warnings = Warnings::default();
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
        );
        if known || SILENT.contains(&k.as_str()) || k.starts_with("__") {
            continue;
        }
        if INTERACTIVE.contains(&k.as_str()) {
            warnings.push(
                WarningKind::Ignored,
                format!("`{k}` (interaction / plugins) is not part of the static render; ignored"),
            );
        } else {
            warnings.push(
                WarningKind::Unknown,
                format!("unknown option `{k}`; ignored"),
            );
        }
    }
    let theme = match top.get("theme") {
        Some(Value::String(t)) if t == "dark" => &DARK,
        Some(Value::String(t)) if t == "light" => &LIGHT,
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

    let data = top.get("data");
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
    for (i, d) in combo_data.iter().enumerate() {
        let Some(cid) = d.get("id").and_then(id) else {
            ctx.eval
                .warnings
                .push(WarningKind::Unknown, "combo without `id`; skipped");
            continue;
        };
        if combo_index.contains_key(&cid) {
            ctx.eval.warnings.push(
                WarningKind::Unknown,
                format!("duplicate combo id `{cid}`; skipped"),
            );
            continue;
        }
        let mut c = combo(
            &mut ctx,
            &Datum { json: d, index: i },
            limits.max_label_chars,
        );
        c.id = cid.clone();
        combo_index.insert(cid, combos.len());
        combos.push(c);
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

    // 节点。
    let node_palette = ctx.palette(Kind::Node, &node_data);
    let mut node_index: HashMap<String, usize> = HashMap::new();
    let mut nodes: Vec<NetNode> = Vec::new();
    let mut node_json: Vec<&Value> = Vec::new();
    for (i, d) in node_data.iter().enumerate() {
        let nid = match d.get("id").and_then(id) {
            Some(n) => n,
            None => {
                ctx.eval
                    .warnings
                    .push(WarningKind::Unknown, "node without `id`; skipped");
                continue;
            }
        };
        if node_index.contains_key(&nid) {
            ctx.eval.warnings.push(
                WarningKind::Unknown,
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
        node_index.insert(nid, nodes.len());
        nodes.push(n);
        node_json.push(d);
    }

    // 边。
    let edge_palette = ctx.palette(Kind::Edge, &edge_data);
    let mut edges: Vec<NetEdge> = Vec::new();
    for (i, d) in edge_data.iter().enumerate() {
        let (Some(s), Some(t)) = (d.get("source").and_then(id), d.get("target").and_then(id))
        else {
            ctx.eval.warnings.push(
                WarningKind::Unknown,
                "edge without source / target; skipped",
            );
            continue;
        };
        let (Some(&si), Some(&ti)) = (node_index.get(&s), node_index.get(&t)) else {
            let combo_end = combo_index.contains_key(&s) || combo_index.contains_key(&t);
            ctx.eval.warnings.push(
                if combo_end {
                    WarningKind::Ignored
                } else {
                    WarningKind::Unknown
                },
                if combo_end {
                    "edges to combos are not supported yet; skipped".to_string()
                } else {
                    "edge refers to a missing node; skipped".to_string()
                },
            );
            continue;
        };
        if d.get("style")
            .and_then(|s| s.get("visibility"))
            .and_then(text)
            .as_deref()
            == Some("hidden")
        {
            continue;
        }
        let mut e = edge(
            &mut ctx,
            &Datum { json: d, index: i },
            edge_palette[i].as_deref(),
            limits.max_label_chars,
        );
        e.source = si;
        e.target = ti;
        edges.push(e);
    }

    let has_positions = nodes.iter().any(|n| n.position.is_some());
    let input = LayoutInput {
        width: canvas.width,
        height: canvas.height,
        nodes: &node_json,
        index: &node_index,
        has_positions,
    };
    let net_layout = layout(&mut ctx, top.get("layout"), &input);
    let net = Network {
        nodes,
        edges,
        combos,
        layout: net_layout,
        canvas,
        dark: theme.dark,
        background: Some(bg),
    };
    Ok(Parsed {
        diagram: Diagram::Network(net),
        title: None,
        warnings: warnings.into_diagnostics(),
        config: Config::default(),
    })
}
