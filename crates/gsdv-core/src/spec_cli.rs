//! `gsdv spec graph [--format json|g6]`：在 CLI 进程内只读计算跨仓库规格关系图（设计 2.3 / 3.2）。
//!
//! 发现仓库 -> 只读加载各仓库的规格树（不迁移、不写盘，不依赖 controller）-> 建图 -> 输出。
//! 工作区根取 `GSDV_WORKSPACE_DIR`，没有时取当前目录；工作区根可以不是 git 仓库、顶层可以没有 `gsdv-spec`。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::spec_graph::{EdgeKind, Graph, NodeKind};
use crate::workflow::{self, GSDV_SPEC_DIR, WorkflowTree};
use crate::workspace_repos::{self, Repos};

/// 工作区根的环境变量。
const WORKSPACE_ENV: &str = "GSDV_WORKSPACE_DIR";
/// g6 里节点标题的最大字符数。
const G6_TITLE_CHARS: usize = 16;
/// 普通节点颜色（设计主色）。
const COLOR_NODE: &str = "#2563EB";
/// 已完成节点颜色。
const COLOR_DONE: &str = "#16a34a";
/// 引用入度 > 1 的节点颜色。
const COLOR_CONTENDED: &str = "#dc2626";
/// 未解析条目颜色。
const COLOR_UNRESOLVED: &str = "#f59e0b";
/// 层级边颜色。
const COLOR_CONTAINS: &str = "#cbd5e1";

/// 用法。
const USAGE: &str = "\
usage:
  gsdv spec graph [--format json|g6]
  gsdv spec add-step REPO#PPPP/TTTT --title TITLE --file FILE
  gsdv spec submit REPO#STEP TEXT

Read-only relation graph of every repository's gsdv-spec under the workspace
($GSDV_WORKSPACE_DIR, else the current directory). json (default) is for machines; g6 prints
options that go straight into a ```g6 block: nodes referenced more than once are red, unresolved
entries are amber diamonds, done nodes are green.

add-step and submit are for a plain Agent terminal: they run only after the user replied `ok`
in this conversation, and only within the turn that reply opened.
";

/// 输出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 机器读的 JSON（默认）。
    Json,
    /// 可直接放进 ```g6 块的 G6 options。
    G6,
}

/// 只读加载的结果。
#[derive(Debug, Default)]
pub struct Loaded {
    /// 发现的仓库。
    pub repos: Repos,
    /// 有 `gsdv-spec` 且加载成功的规格树。
    pub trees: Vec<WorkflowTree>,
    /// 有 `gsdv-spec` 但加载失败的仓库：(相对路径, 错误)。
    pub errors: Vec<(PathBuf, String)>,
}

/// 运行 `gsdv spec …` 并返回退出码。
///
/// 例：`["graph", "--format", "g6"]` -> 打印 g6 options，0；`["graph", "--format", "svg"]` -> 2。
pub fn run(args: impl IntoIterator<Item = String>) -> i32 {
    let args: Vec<String> = args.into_iter().collect();
    if matches!(
        args.first().map(String::as_str),
        Some("add-step" | "submit")
    ) {
        return run_agent(&args);
    }
    let format = match parse_args(args) {
        Ok(Some(format)) => format,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(error) => {
            eprintln!("gsdv spec: {error}\n{USAGE}");
            return 2;
        }
    };
    let root = match workspace_root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("gsdv spec: {error}");
            return 1;
        }
    };
    let loaded = load(&root);
    let graph = Graph::build(&loaded.trees, &loaded.repos);
    let value = match format {
        Format::Json => graph_json(&loaded, &graph),
        Format::G6 => graph_g6(&loaded, &graph),
    };
    match serde_json::to_string_pretty(&value) {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(error) => {
            eprintln!("gsdv spec: {error}");
            1
        }
    }
}

/// 普通 agent 的 spec 写命令：经 socket 交给 gsdv，凭 `GSDV_SPEC_TOKEN`，且用户须在本轮回复过 ok（2.11）。
///
/// 例：`["submit", "api#k3f9aa", "修复"]` -> 打印 `{"change":"c91"}`，0；没有 ok -> 打印原因，1。
fn run_agent(args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = crate::nmk_socket::parse_agent(&words).and_then(|command| {
        crate::nmk_socket::call_with(crate::workspace::nmk::SPEC_TOKEN_ENV, command)
    });
    match result {
        Ok(value) => {
            println!("{value}");
            0
        }
        Err(error) => {
            eprintln!("gsdv spec: {error:#}");
            1
        }
    }
}

/// 解析参数；`Ok(None)` 表示打印用法。
///
/// 例：`["graph"]` -> `Ok(Some(Json))`；`["graph", "--format=g6"]` -> `Ok(Some(G6))`；`["--help"]` -> `Ok(None)`。
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Format>, String> {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        Some("graph") => {}
        None | Some("--help" | "-h" | "help") => return Ok(None),
        Some(other) => return Err(format!("unknown command `{other}`")),
    }
    let mut format = Format::Json;
    while let Some(arg) = args.next() {
        let value = match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--format" => args.next().ok_or("--format needs json or g6")?,
            other => match other.strip_prefix("--format=") {
                Some(value) => value.to_owned(),
                None => return Err(format!("unknown argument `{other}`")),
            },
        };
        format = match value.as_str() {
            "json" => Format::Json,
            "g6" => Format::G6,
            other => return Err(format!("unknown format `{other}` (json or g6)")),
        };
    }
    Ok(Some(format))
}

/// 工作区根：`GSDV_WORKSPACE_DIR` 或当前目录，规范化为绝对路径（根仓库的名字取它的目录名）。
///
/// 例：`GSDV_WORKSPACE_DIR=/w/zettos` -> `/w/zettos`。
fn workspace_root() -> Result<PathBuf, String> {
    let root = match std::env::var_os(WORKSPACE_ENV).filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::current_dir().map_err(|error| error.to_string())?,
    };
    root.canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))
}

/// 发现仓库并只读加载其中有 `gsdv-spec` 的规格树（没有的跳过，G6=b）。
///
/// 例：`/w`（非 git、无顶层 spec）下 `core/a`、`svc/b` 都有 spec -> 两棵树。
pub fn load(root: &Path) -> Loaded {
    let repos = workspace_repos::discover(root);
    let mut loaded = Loaded::default();
    for repo in &repos.list {
        if !repo.path.join(GSDV_SPEC_DIR).is_dir() {
            continue;
        }
        match workflow::load_workflow_tree_at_repo(root, &repo.rel) {
            Ok(tree) => loaded.trees.push(tree),
            Err(error) => loaded.errors.push((repo.rel.clone(), error)),
        }
    }
    loaded.repos = repos;
    loaded
}

/// 图的 JSON：`nodes`、`edges`、`problems`（未解析条目）、`lints`、`collisions`、`errors`、`skipped`。
///
/// 例：一个协同 task 引用一个 step -> `edges` 里有 `{"kind": "ref", "no": 1, …}`。
pub fn graph_json(loaded: &Loaded, graph: &Graph) -> Value {
    let id = |index: usize| graph.nodes[index].id.clone();
    let nodes = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| {
            let (done, total) = graph.progress(index);
            json!({
                "id": node.id,
                "kind": node.kind.as_str(),
                "repo": node.repo.display().to_string(),
                "title": node.title,
                "document": node.document.display().to_string(),
                "done": graph.done(index),
                "steps": [done, total],
                "in_refs": graph.in_refs(index),
                "intent": node.intent,
                "target_branch": node.target_branch,
            })
        })
        .collect::<Vec<_>>();
    let edges = graph
        .edges
        .iter()
        .map(|edge| {
            json!({
                "from": id(edge.from),
                "to": id(edge.to),
                "kind": edge.kind.as_str(),
                "doc": edge.doc.map(id),
                "no": edge.no,
            })
        })
        .collect::<Vec<_>>();
    let problems = graph
        .unresolved
        .iter()
        .map(|problem| {
            json!({
                "doc": id(problem.doc),
                "no": problem.no,
                "target": problem.target,
                "reason": problem.reason.to_string(),
            })
        })
        .collect::<Vec<_>>();
    let lints = graph
        .lints
        .iter()
        .map(|lint| json!({"doc": lint.doc, "message": lint.error.to_string()}))
        .collect::<Vec<_>>();
    let errors = loaded
        .errors
        .iter()
        .map(|(repo, error)| json!({"repo": repo.display().to_string(), "error": error}))
        .collect::<Vec<_>>();
    let collisions = loaded
        .repos
        .collisions
        .iter()
        .map(|(name, paths)| {
            let paths = paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>();
            (name.clone(), json!(paths))
        })
        .collect::<serde_json::Map<_, _>>();
    let skipped = graph
        .skipped
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    json!({
        "nodes": nodes,
        "edges": edges,
        "problems": problems,
        "lints": lints,
        "collisions": collisions,
        "errors": errors,
        "skipped": skipped,
    })
}

/// 图的 G6 options：仓库为 combo（combo-combined 布局），层级边浅灰，引用边蓝色带编号，前置边琥珀虚线；
/// 入度 > 1 的节点红色，未解析条目为琥珀菱形占位节点，已完成节点绿色。
///
/// 例：未解析的 `[3] ghost#a1b2c3` -> 占位节点 `?zettos-task#a1b2/c3d4[3]` 与一条虚线。
pub fn graph_g6(loaded: &Loaded, graph: &Graph) -> Value {
    let combo_of = |repo: &Path| {
        let rel = repo.display().to_string();
        if rel.is_empty() { ".".to_owned() } else { rel }
    };
    let mut nodes = Vec::new();
    for (index, node) in graph.nodes.iter().enumerate() {
        let in_refs = graph.in_refs(index);
        let done = graph.done(index);
        let fill = if in_refs > 1 {
            COLOR_CONTENDED
        } else if done {
            COLOR_DONE
        } else {
            COLOR_NODE
        };
        let (shape, size) = match node.kind {
            NodeKind::Project => ("rect", json!([28, 18])),
            NodeKind::Task => ("circle", json!(18)),
            NodeKind::Step => ("circle", json!(12)),
        };
        let short = node.id.rsplit(['#', '/']).next().unwrap_or_default();
        nodes.push(json!({
            "id": node.id,
            "type": shape,
            "combo": combo_of(&node.repo),
            "data": {"kind": node.kind.as_str(), "done": done, "in_refs": in_refs},
            "style": {
                "size": size,
                "fill": fill,
                "labelText": format!("{} #{short}", truncate(&node.title, G6_TITLE_CHARS)),
            },
        }));
    }
    let mut edges = graph
        .edges
        .iter()
        .map(|edge| {
            let from = &graph.nodes[edge.from].id;
            let to = &graph.nodes[edge.to].id;
            let style = match edge.kind {
                EdgeKind::Contains => json!({"stroke": COLOR_CONTAINS}),
                EdgeKind::Ref => json!({
                    "stroke": COLOR_NODE,
                    "endArrow": true,
                    "labelText": format!("[{}]", edge.no.unwrap_or_default()),
                }),
                EdgeKind::Before => json!({
                    "stroke": COLOR_UNRESOLVED,
                    "endArrow": true,
                    "lineDash": [4, 4],
                    "labelText": format!("前置 [{}]", edge.no.unwrap_or_default()),
                }),
            };
            json!({"source": from, "target": to, "data": {"kind": edge.kind.as_str()}, "style": style})
        })
        .collect::<Vec<_>>();
    for problem in &graph.unresolved {
        let doc = &graph.nodes[problem.doc];
        let id = format!("?{}[{}]", doc.id, problem.no);
        nodes.push(json!({
            "id": id,
            "type": "diamond",
            "combo": combo_of(&doc.repo),
            "data": {"kind": "unresolved", "reason": problem.reason.to_string()},
            "style": {
                "size": 14,
                "fill": COLOR_UNRESOLVED,
                "labelText": format!("[{}] {}", problem.no, problem.target),
            },
        }));
        edges.push(json!({
            "source": doc.id,
            "target": id,
            "data": {"kind": "unresolved"},
            "style": {"stroke": COLOR_UNRESOLVED, "lineDash": [2, 2], "endArrow": true},
        }));
    }
    let mut combos = graph
        .nodes
        .iter()
        .map(|node| node.repo.clone())
        .collect::<Vec<_>>();
    combos.sort();
    combos.dedup();
    let combos = combos
        .iter()
        .map(|repo| {
            let label = loaded
                .repos
                .by_rel(repo)
                .map(|found| found.name.clone())
                .unwrap_or_else(|| combo_of(repo));
            json!({"id": combo_of(repo), "style": {"labelText": label}})
        })
        .collect::<Vec<_>>();
    json!({
        "data": {"nodes": nodes, "edges": edges, "combos": combos},
        "node": {"style": {"labelPlacement": "bottom"}},
        // combo-combined：各仓库各自布局再整体排布；dagre 遇到跨仓库边会让仓库框重叠。
        "layout": {"type": "combo-combined"},
    })
}

/// 截到 `max` 个字符，超出时以 `…` 结尾。例：`("上传重试与幂等", 4)` -> `上传重…`。
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out = text.chars().take(max.saturating_sub(1)).collect::<String>();
    out.push('…');
    out
}

#[cfg(test)]
#[path = "spec_cli_test.rs"]
mod tests;
