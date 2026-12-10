//! 需求与引用关系图（G6）：仓库是 combo；project（方块）、task（圆角块）、step（圆）是节点，层级边
//! 浅灰，双击 project / task 折叠它下面的部分；引用边连协同项与部分，前置边为琥珀虚线；
//! 颜色表示状态，阻塞或未就绪的 step 呼吸。
//!
//! 只有仓库一层 combo：project / task 也做成嵌套 combo 时，字符格渲染的框比布局给的大，
//! 相邻仓库框会互相压住（termdiagram 自检失败），所以层级用节点 + 边表达。
use super::Snapshot;
use super::facts::{Facts, Status};
use crate::spec_graph::{EdgeKind, NodeKind};
use serde_json::{Value, json};
use std::path::Path;

/// step 标签的最大字符数。
const LABEL_CHARS: usize = 12;
/// task / project 标签的最大字符数。
const PARENT_LABEL_CHARS: usize = 14;
/// 层级边颜色。
const COLOR_CONTAINS: &str = "#cbd5e1";
/// 引用边颜色（设计主色）。
const COLOR_REF: &str = "#2563eb";
/// 前置边与未就绪呼吸的颜色。
const COLOR_WAIT: &str = "#f59e0b";
/// 未解析条目颜色。
const COLOR_UNRESOLVED: &str = "#f59e0b";
/// 仓库 combo 的边框色。
const COLOR_REPO: &str = "#94a3b8";
/// 图的布局视口高度（px）。
const HEIGHT: u32 = 520;

/// 关系图的 G6 options。
///
/// 例：协同 task `orbit-api#cmyr/daux` 列 `[3] orbit-web#6r6z1y（前置：[1]）` ->
/// 节点 `orbit-api#cmyr/daux`（标签带「协同 3/4」）、边 `ref:orbit-api#cmyr/daux:3` 与
/// `before:orbit-api#cmyr/daux:1:orbit-web#qkia/m8io/6r6z1y`。
pub fn spec(snapshot: &Snapshot, facts: &Facts) -> Value {
    let graph = snapshot.facts.graph.as_ref();
    let mut repos: Vec<&Path> = graph.nodes.iter().map(|node| node.repo.as_path()).collect();
    repos.sort();
    repos.dedup();
    let combos: Vec<Value> = repos
        .iter()
        .map(|rel| {
            let label = snapshot
                .facts
                .repos
                .by_rel(rel)
                .map(|repo| repo.name.clone())
                .unwrap_or_else(|| repo_combo(rel));
            json!({
                "id": repo_combo(rel),
                "style": {"labelText": label, "stroke": COLOR_REPO, "lineDash": [4, 4]},
            })
        })
        .collect();
    let mut nodes = Vec::new();
    for (at, node) in graph.nodes.iter().enumerate() {
        let fact = &facts.nodes[at];
        let mut style = match node.kind {
            NodeKind::Step => json!({
                "size": 14,
                "labelText": truncate(&node.title, LABEL_CHARS),
            }),
            NodeKind::Task | NodeKind::Project => {
                let parts = graph.parts(at);
                let mut label = truncate(&node.title, PARENT_LABEL_CHARS);
                if !parts.is_empty() {
                    let done = parts.iter().filter(|part| graph.done(**part)).count();
                    label = format!("{label} · 协同 {done}/{}", parts.len());
                }
                let (size, radius) = if node.kind == NodeKind::Project {
                    (json!([30, 18]), 2)
                } else {
                    (json!([24, 16]), 8)
                };
                json!({"size": size, "radius": radius, "labelText": label})
            }
        };
        style["fill"] = json!(fact.status.color());
        // 只标需要关注的：阻塞（红）或有在途变更但前置未完成（琥珀）。
        if fact.status == Status::Blocked {
            style["breathe"] = json!({"color": Status::Blocked.color()});
        } else if !fact.unready.is_empty() {
            style["breathe"] = json!({"color": COLOR_WAIT});
            style["stroke"] = json!(COLOR_WAIT);
            style["lineWidth"] = json!(2);
        }
        let shape = if node.kind == NodeKind::Step {
            "circle"
        } else {
            "rect"
        };
        nodes.push(json!({
            "id": node.id,
            "type": shape,
            "combo": repo_combo(&node.repo),
            "data": {"status": fact.status.label(), "kind": node.kind.as_str()},
            "style": style,
        }));
    }
    let mut edges = Vec::new();
    for edge in &graph.edges {
        let from = &graph.nodes[edge.from].id;
        let to = &graph.nodes[edge.to].id;
        let doc = edge
            .doc
            .map(|doc| graph.nodes[doc].id.as_str())
            .unwrap_or_default();
        let no = edge.no.unwrap_or_default();
        edges.push(match edge.kind {
            EdgeKind::Contains => json!({
                "id": format!("contains:{to}"),
                "source": from,
                "target": to,
                "style": {"stroke": COLOR_CONTAINS},
            }),
            EdgeKind::Ref => json!({
                "id": format!("ref:{doc}:{no}"),
                "source": from,
                "target": to,
                "style": {"stroke": COLOR_REF, "endArrow": true, "labelText": format!("[{no}]")},
            }),
            EdgeKind::Before => json!({
                "id": format!("before:{doc}:{no}:{to}"),
                "source": from,
                "target": to,
                "style": {"stroke": COLOR_WAIT, "endArrow": true, "lineDash": [4, 4],
                          "labelText": "前置"},
            }),
        });
    }
    for problem in &graph.unresolved {
        let doc = &graph.nodes[problem.doc];
        let id = format!("?{}[{}]", doc.id, problem.no);
        nodes.push(json!({
            "id": id,
            "type": "diamond",
            "combo": repo_combo(&doc.repo),
            "data": {"status": "未解析", "kind": "unresolved"},
            "style": {"size": 12, "fill": COLOR_UNRESOLVED,
                      "labelText": truncate(&format!("[{}] {}", problem.no, problem.target), LABEL_CHARS)},
        }));
        edges.push(json!({
            "id": format!("unresolved:{}:{}", doc.id, problem.no),
            "source": doc.id,
            "target": id,
            "style": {"stroke": COLOR_UNRESOLVED, "lineDash": [2, 2], "endArrow": true},
        }));
    }
    json!({
        "height": HEIGHT,
        "data": {"nodes": nodes, "edges": edges, "combos": combos},
        "node": {"style": {"labelPlacement": "bottom", "labelFontSize": 10}},
        // 状态一变，节点颜色与呼吸按 id 过渡，位置不动。
        "animation": {"duration": 600, "easing": "ease-out-cubic"},
        // combo-combined：各仓库各自布局再整体排布；跨仓库的引用边不让仓库框重叠。
        "layout": {"type": "combo-combined"},
        "plugins": [{"type": "legend", "nodeField": "status", "position": "bottom"}],
    })
}

/// 仓库 combo 的 id。例：`apps/orbit-web` -> `repo:apps/orbit-web`；工作区自身 -> `repo:.`。
fn repo_combo(rel: &Path) -> String {
    let rel = rel.display().to_string();
    format!("repo:{}", if rel.is_empty() { "." } else { rel.as_str() })
}

/// 截到 `max` 个字符，超出时以 `…` 结尾。例：`("任务标签创建、展示与筛选", 6)` -> `任务标签创…`。
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out = text.chars().take(max.saturating_sub(1)).collect::<String>();
    out.push('…');
    out
}
