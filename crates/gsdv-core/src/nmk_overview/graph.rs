//! 需求与引用关系图（G6）：仓库、project、task 是逐层嵌套的矩形 combo，step（圆）是 task 里的节点；
//! 双击 combo 按 G6 `collapse-expand` 折叠成一个节点（再双击展开）。引用边连协同项与部分（可以连到
//! combo 上），前置边为琥珀虚线；颜色表示状态（combo 是边框色与浅底，折叠后是填充色），阻塞或未就绪的
//! step 呼吸。
use super::Snapshot;
use super::facts::{Facts, Status};
use crate::spec_graph::{EdgeKind, NodeKind};
use serde_json::{Value, json};
use std::path::Path;

/// step 标签的最大字符数。
const LABEL_CHARS: usize = 12;
/// task / project 标签的最大字符数。
const PARENT_LABEL_CHARS: usize = 14;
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
/// combo `orbit-api#cmyr/daux`（标签带「协同 3/4」，父 combo 是它的 project）、边 `ref:orbit-api#cmyr/daux:3` 与
/// `before:orbit-api#cmyr/daux:1:orbit-web#qkia/m8io/6r6z1y`。
pub fn spec(snapshot: &Snapshot, facts: &Facts) -> Value {
    let graph = snapshot.facts.graph.as_ref();
    let mut repos: Vec<&Path> = graph.nodes.iter().map(|node| node.repo.as_path()).collect();
    repos.sort();
    repos.dedup();
    let mut combos: Vec<Value> = repos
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
    // 节点（或 combo）所在的 combo：有层级父节点时是父 project / task，否则是仓库。
    let parent_combo = |at: usize| -> String {
        let node = &graph.nodes[at];
        match node.parent {
            Some(parent) => graph.nodes[parent].id.clone(),
            None => repo_combo(&node.repo),
        }
    };
    let mut nodes = Vec::new();
    for (at, node) in graph.nodes.iter().enumerate() {
        let fact = &facts.nodes[at];
        let data = json!({"status": fact.status.label(), "kind": node.kind.as_str()});
        if node.kind != NodeKind::Step {
            let parts = graph.parts(at);
            let mut label = truncate(&node.title, PARENT_LABEL_CHARS);
            if !parts.is_empty() {
                let done = parts.iter().filter(|part| graph.done(**part)).count();
                label = format!("{label} · 协同 {done}/{}", parts.len());
            }
            let color = fact.status.color();
            let mut style = json!({
                "labelText": label,
                "fill": fact.status.tint(),
                "stroke": color,
                "collapsedFill": color,
            });
            // 只标需要关注的：有在途变更但前置未完成（琥珀粗边框）。
            if fact.status != Status::Blocked && !fact.unready.is_empty() {
                style["stroke"] = json!(COLOR_WAIT);
                style["lineWidth"] = json!(2);
            }
            combos.push(json!({
                "id": node.id,
                "combo": parent_combo(at),
                "data": data,
                "style": style,
            }));
            continue;
        }
        let mut style = json!({
            "size": 14,
            "labelText": truncate(&node.title, LABEL_CHARS),
            "fill": fact.status.color(),
        });
        // 只标需要关注的：阻塞（红）或有在途变更但前置未完成（琥珀）。
        if fact.status == Status::Blocked {
            style["breathe"] = json!({"color": Status::Blocked.color()});
        } else if !fact.unready.is_empty() {
            style["breathe"] = json!({"color": COLOR_WAIT});
            style["stroke"] = json!(COLOR_WAIT);
            style["lineWidth"] = json!(2);
        }
        nodes.push(json!({
            "id": node.id,
            "type": "circle",
            "combo": parent_combo(at),
            "data": data,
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
        match edge.kind {
            // 层级就是 combo 的嵌套，不再画边。
            EdgeKind::Contains => {}
            EdgeKind::Ref => edges.push(json!({
                "id": format!("ref:{doc}:{no}"),
                "source": from,
                "target": to,
                "style": {"stroke": COLOR_REF, "endArrow": true, "labelText": format!("[{no}]")},
            })),
            EdgeKind::Before => edges.push(json!({
                "id": format!("before:{doc}:{no}:{to}"),
                "source": from,
                "target": to,
                "style": {"stroke": COLOR_WAIT, "endArrow": true, "lineDash": [4, 4],
                          "labelText": "前置"},
            })),
        }
    }
    for problem in &graph.unresolved {
        let doc = &graph.nodes[problem.doc];
        let id = format!("?{}[{}]", doc.id, problem.no);
        // 与写这条引用的文档（project / task combo）同层：边从文档 combo 连出来。
        nodes.push(json!({
            "id": id,
            "type": "diamond",
            "combo": parent_combo(problem.doc),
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
        // G6 autoFit：开始时把图适应到画布（面板宽度）；终端不能缩放，宿主取最紧凑的排版。
        "autoFit": "view",
        "data": {"nodes": nodes, "edges": edges, "combos": combos},
        "node": {"style": {"labelPlacement": "bottom", "labelFontSize": 10}},
        // 嵌套三层：矩形比圆（直径取对角线，逐层放大）紧凑。
        "combo": {"type": "rect"},
        // 状态一变，节点颜色与呼吸按 id 过渡，位置不动。
        "animation": {"duration": 600, "easing": "ease-out-cubic"},
        // combo-combined：每层 combo 各自布局再整体排布；跨仓库的引用边不让仓库框重叠。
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
