//! 树布局的选项 → graphlayout 参数：`compact-box`、`dendrogram`、`indented`、`mindmap`（@antv/hierarchy）、
//! `fishbone`、`snake`（G6 自己的）。`getWidth` / `getHeight` / `getHGap` / `getVGap` / `getSubTreeSep` /
//! `getRibSep` / `indent` 是值或回调（逐节点求值，`d` 是节点数据）；`getSide` 只对根的子节点求值，
//! `i` 是它在根的子节点里的下标（G6 `getSide(child, index)`）。

use crate::force::{ignore, node_param};
use crate::layout::{LayoutInput, f};
use crate::style::Ctx;
use crate::value::{Datum, sides, text, truthy};
use diagram::diag::WarningKind;
use diagram::network::NetLayout;
use graphlayout::{
    FishboneLayout, Forest, Param, Side, SnakeLayout, TreeDirection, TreeKind, TreeLayout,
};
use serde_json::{Map, Value};

/// 方向选项。示例：`"rl"` -> `RL`；没给 -> `LR`；`"TB"` 但 `allowed` 只有 LR / RL / H -> `LR`（警告）。
fn direction(
    ctx: &mut Ctx,
    o: &Map<String, Value>,
    layout: &str,
    allowed: &[TreeDirection],
) -> TreeDirection {
    let Some(s) = o.get("direction").and_then(text) else {
        return TreeDirection::LR;
    };
    let d = match s.to_ascii_uppercase().as_str() {
        "LR" => Some(TreeDirection::LR),
        "RL" => Some(TreeDirection::RL),
        "TB" => Some(TreeDirection::TB),
        "BT" => Some(TreeDirection::BT),
        "H" => Some(TreeDirection::H),
        "V" => Some(TreeDirection::V),
        _ => None,
    };
    match d {
        Some(d) if allowed.contains(&d) => d,
        _ => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("{layout} direction `{s}` is not supported; using LR"),
            );
            TreeDirection::LR
        }
    }
}

/// 每个节点的 `getSide`（只算根的子节点；值是 `'left'` / `'right'`）。
///
/// 示例：`{"expr": "d.id == 'a' ? 'left' : 'right'"}`、根的子节点 a、b -> a 在左、b 在右，其他节点 `None`。
fn sides_of(ctx: &mut Ctx, inp: &LayoutInput, v: Option<&Value>) -> Vec<Option<Side>> {
    let mut out = vec![None; inp.nodes.len()];
    let Some(v) = v else { return out };
    let pairs: Vec<(usize, usize)> = inp.edges.iter().map(|&(_, s, t)| (s, t)).collect();
    let forest = Forest::new(inp.nodes.len(), &pairs);
    for &r in &forest.roots {
        for (i, &c) in forest.children[r].iter().enumerate() {
            let datum = Datum {
                json: inp.nodes[c],
                index: i,
            };
            out[c] = match ctx
                .eval
                .value(v, &datum, "layout.getSide")
                .and_then(|s| text(&s))
            {
                Some(s) if s == "left" => Some(Side::Left),
                Some(s) if s == "right" => Some(Side::Right),
                _ => None,
            };
        }
    }
    out
}

/// 不支持的盒子选项（`getPreH` / `getPreV`：原版每次平移都再加一次，静态图里少见）。
fn unsupported(ctx: &mut Ctx, o: &Map<String, Value>, layout: &str) {
    ignore(ctx, o, layout, &["getPreH", "getPreV"]);
}

/// @antv/hierarchy 的四种树布局。示例：`{"type": "mindmap", "direction": "H", "getHGap": {"expr": "50"}}`
/// -> 脑图、左右分树、横向间距 50。
pub fn hierarchy(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput, ty: &str) -> NetLayout {
    use TreeDirection::*;
    let all = [LR, RL, TB, BT, H, V];
    let (kind, dirs): (TreeKind, &[TreeDirection]) = match ty {
        "dendrogram" => (
            TreeKind::Dendrogram {
                node_sep: f(o, "nodeSep").unwrap_or(20.0),
                rank_sep: f(o, "rankSep").unwrap_or(200.0),
                sub_tree_sep: f(o, "subTreeSep").unwrap_or(10.0),
            },
            &all,
        ),
        "indented" => (
            TreeKind::Indented {
                indent: match node_param(ctx, inp, o.get("indent"), "layout.indent") {
                    Param::Default => Param::Const(20.0),
                    p => p,
                },
                drop_cap: o.get("dropCap").is_none_or(truthy),
                center: o.get("align").and_then(text).as_deref() == Some("center"),
            },
            &[LR, RL, H],
        ),
        "mindmap" => (
            TreeKind::Mindmap {
                sub_tree_sep: node_param(ctx, inp, o.get("getSubTreeSep"), "layout.getSubTreeSep"),
            },
            &all,
        ),
        _ => (TreeKind::CompactBox, &all),
    };
    let radial = o.get("radial").is_some_and(truthy);
    if radial && ty == "indented" {
        ctx.eval.warnings.push(
            WarningKind::Ignored,
            "indented has no radial variant; ignored",
        );
    }
    unsupported(ctx, o, ty);
    let direction = direction(ctx, o, ty, dirs);
    let side = if matches!(direction, H | V) {
        sides_of(ctx, inp, o.get("getSide"))
    } else {
        Vec::new()
    };
    NetLayout::Tree(Box::new(TreeLayout {
        kind,
        direction,
        width: node_param(ctx, inp, o.get("getWidth"), "layout.getWidth"),
        height: node_param(ctx, inp, o.get("getHeight"), "layout.getHeight"),
        hgap: node_param(ctx, inp, o.get("getHGap"), "layout.getHGap"),
        vgap: node_param(ctx, inp, o.get("getVGap"), "layout.getVGap"),
        side,
        radial: radial && ty != "indented",
        fixed_root: o.get("fixedRoot").is_none_or(truthy),
        fit: None,
    }))
}

/// 鱼骨图。示例：`{"type": "fishbone", "hGap": 40, "vGap": 60, "direction": "LR"}` -> 鱼头在左。
pub fn fishbone(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    let rl = match o
        .get("direction")
        .and_then(text)
        .map(|s| s.to_ascii_uppercase())
    {
        None => true,
        Some(s) if s == "RL" => true,
        Some(s) if s == "LR" => false,
        Some(s) => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("fishbone direction `{s}` is not supported; using RL"),
            );
            true
        }
    };
    NetLayout::Fishbone(Box::new(FishboneLayout {
        right_to_left: rl,
        hgap: f(o, "hGap"),
        vgap: f(o, "vGap"),
        rib_sep: node_param(ctx, inp, o.get("getRibSep"), "layout.getRibSep"),
        node_size: o.get("nodeSize").and_then(crate::value::size),
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        fit: None,
    }))
}

/// 蛇形。示例：`{"type": "snake", "cols": 3, "rowGap": 80}` -> 3 列、行间距 80。
pub fn snake(ctx: &mut Ctx, o: &Map<String, Value>, inp: &LayoutInput) -> NetLayout {
    if o.get("sortBy").is_some() {
        ctx.eval.warnings.push(
            WarningKind::Ignored,
            "snake `sortBy` comparator is not supported; using the topological order",
        );
    }
    NetLayout::Snake(Box::new(SnakeLayout {
        cols: f(o, "cols")
            .filter(|v| *v >= 1.0)
            .map_or(5, |v| v.min(10_000.0) as usize),
        padding: o.get("padding").and_then(sides).unwrap_or([0.0; 4]),
        row_gap: f(o, "rowGap"),
        col_gap: f(o, "colGap"),
        clockwise: o.get("clockwise").is_none_or(truthy),
        node_size: o.get("nodeSize").and_then(crate::value::size),
        width: f(o, "width").unwrap_or(inp.width),
        height: f(o, "height").unwrap_or(inp.height),
        fit: None,
    }))
}
