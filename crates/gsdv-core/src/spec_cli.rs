//! `gsdv spec graph [--format json|g6]`：在 CLI 进程内只读计算跨仓库规格关系图（设计 2.3 / 3.2）。
//!
//! 发现仓库 -> 各仓库的规格从规格分支读（G1：CLI 自己的规格检出，放在 gsdv 自管目录，不碰仓库目录与
//! gsdv 进程的检出）-> 建图 -> 输出。仓库目录切在别的分支时图仍完整；规格分支不可用（没有默认分支、
//! 分支上还没有 `gsdv-spec`）时才退回只读仓库目录，并在 `sources` 里写明原因。
//! 工作区根取 `GSDV_WORKSPACE_DIR`，没有时取当前目录；工作区根可以不是 git 仓库、顶层可以没有 `gsdv-spec`。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::spec_graph::{EdgeKind, Graph, NodeKind};
use crate::spec_source::{self, Checkout, Synced};
use crate::workflow::{self, WorkflowTree};
use crate::workspace_repos::{self, Repo, Repos};

/// gsdv 自管目录下 CLI 自己的规格检出子目录：`<store>/nmk/<ws>/spec-cli`（与 gsdv 进程的 `spec` 分开，
/// 两个进程不共用私有索引）。
const CLI_SPEC_SUBDIR: &str = "spec-cli";
/// 串行化同一工作区多个 CLI 进程的检出写入的锁文件名（在 `spec-cli` 旁边）。
const CLI_LOCK_FILE: &str = "spec-cli.lock";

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
  gsdv spec submit REPO#STEP TEXT [--m M]

Read-only relation graph of every repository's gsdv-spec under the workspace
($GSDV_WORKSPACE_DIR, else the current directory). json (default) is for machines; g6 prints
options that go straight into a ```g6 block: nodes referenced more than once are red, unresolved
entries are amber diamonds, done nodes are green.
`unused_panels` in the json lists panels in gsdv-spec/.panels no document refers to any more.

Repositories are read from their spec branch (the documents a K and every N use), also when the
repository directory is on another branch; `sources` says where each one came from.

add-step and submit are for a plain Agent terminal, only when the user explicitly asked to hand
work over to NMK, and only while the workspace's NMK runs (otherwise both are refused):
  - add-step commits a new step to the repository's spec branch; never edit files under
    gsdv-spec/ yourself;
  - first tell the user the task, the step title and body (behavior, acceptance, a
    `### 需要验证如下` section of `#### … case` items) and the brief you will submit, then end the
    turn; run add-step and submit only after the user replied exactly `ok`, within the turn that
    reply opened (gsdv does not check this);
  - submit mails the step to --m M, else the M that owns the step, else the workspace's only M;
    when it is refused because several M could take it, ask the user which M in this
    conversation and retry with --m M.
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
    /// 没有文档引用的面板（`gsdv-spec/.panels`）：(仓库相对路径, uuid)。
    pub unused_panels: Vec<(PathBuf, String)>,
    /// 有 `gsdv-spec` 但加载失败的仓库：(相对路径, 错误)。
    pub errors: Vec<(PathBuf, String)>,
    /// 进了图的仓库各自读自哪里（相对路径为键）。
    pub sources: std::collections::BTreeMap<PathBuf, Source>,
    /// gsdv 设置的目标分支（它最近保存的台账）。
    pub branches: crate::nmk_target::TargetBranches,
}

/// 一个仓库的规格读自哪里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// 规格分支（CLI 的规格检出），例：`main`。
    Branch(String),
    /// 仓库目录（规格分支不可用），带原因。
    Directory(String),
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

/// 普通 agent 的 spec 写命令：经 socket 交给 gsdv，凭 `GSDV_SPEC_TOKEN`；工作区的 NMK 没在运行时被拒。
///
/// 例：`["submit", "api#k3f9aa", "修复"]` -> 打印「已交给 m1：…」，0；NMK 没在运行 -> 打印原因，1。
fn run_agent(args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = crate::nmk_cli::parse_agent(&words)
        .and_then(|command| crate::nmk_socket::call_plain(command));
    match result {
        Ok(serde_json::Value::String(text)) => {
            println!("{text}");
            0
        }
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

/// 发现仓库并加载有规格的仓库：规格分支可用时读它（CLI 的规格检出），否则只读仓库目录（G6=b：都没有规格的跳过）。
///
/// 例：`/w`（非 git、无顶层 spec）下 `core/a` 目录切在 `release/1.0`、规格分支 `main` -> 读 `main` 上的文档。
pub fn load(root: &Path) -> Loaded {
    let repos = workspace_repos::discover(root);
    let mut loaded = Loaded::default();
    // gsdv 按它打开的工作区路径（不一定规范化，例如 /tmp 与 /private/tmp）给自管目录取名：agent 环境里的
    // GSDV_WORKSPACE_DIR 原样就是那个路径。
    let base = std::env::var_os(WORKSPACE_ENV)
        .filter(|value| !value.is_empty())
        .and_then(|raw| crate::nmk_worktree::workspace_dir(Path::new(&raw)))
        .or_else(|| crate::nmk_worktree::workspace_dir(root));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok();
    // 同一工作区的 CLI 进程串行写自己的检出；第一次要写时才拿锁，锁随文件句柄释放。
    let mut lock = None;
    // 目标分支归 gsdv：读它最近一次保存的台账（只读）。
    loaded.branches = crate::data::load_nmk_target_branches(root);
    for repo in &repos.list {
        let setting = loaded.branches.repos.get(&repo.rel).cloned();
        let branch = match (&runtime, base.as_deref()) {
            (Some(runtime), Some(base)) => runtime
                .block_on(spec_branch(base, repo, setting.as_deref()))
                .and_then(|branch| {
                    if lock.is_none() {
                        lock = lock_cli_checkouts(base);
                    }
                    let follow = setting.is_none();
                    runtime.block_on(branch_read(base, repo, branch, follow))
                }),
            _ => Err("没有 gsdv 存储目录".to_owned()),
        };
        let (read, source) = match branch {
            Ok((dir, branch)) => (dir, Source::Branch(branch)),
            Err(_) if !workflow::has_workflow_spec(&repo.path) => continue,
            Err(reason) => (repo.path.clone(), Source::Directory(reason)),
        };
        let unused = crate::panel::refs::unused(&read.join(workflow::GSDV_SPEC_DIR));
        let unused = unused.into_iter().map(|uuid| (repo.rel.clone(), uuid));
        loaded.unused_panels.extend(unused);
        match workflow::load_workflow_tree_from(root, &repo.rel, &read) {
            Ok(tree) => {
                loaded.trees.push(tree);
                loaded.sources.insert(repo.rel.clone(), source);
            }
            Err(error) => loaded.errors.push((repo.rel.clone(), error)),
        }
    }
    loaded.repos = repos;
    loaded
}

/// 一个仓库的规格分支：gsdv 的设置 > gsdv 进程检出里 root.md 的 `目标分支：` 行 > 仓库目录里的
/// 同一行 > `origin/HEAD`；都没有时 Err（退回读目录的原因）。
/// 例：gsdv 设了 `release/1.0` -> `Ok("release/1.0")`；没设、检出的 root.md 写 `目标分支：main` -> `Ok("main")`。
async fn spec_branch(base: &Path, repo: &Repo, setting: Option<&str>) -> Result<String, String> {
    if let Some(branch) = setting {
        return Ok(branch.to_owned());
    }
    let declared = crate::workflow_load::root_decl(&Checkout::of(base, repo).root)
        .or_else(|| crate::workflow_load::root_decl(&repo.path));
    let origin = crate::nmk_target::origin_head(&repo.path)
        .await
        .ok()
        .flatten();
    crate::nmk_target::pick_default(declared.as_deref(), origin.as_deref())
        .map_err(|error| error.to_string())
}

/// 把规格分支物化到 CLI 自己的检出并返回它的根；`follow` 时（gsdv 还没设置，分支来自 `目标分支：` 行）以分支自己
/// root.md 的 `目标分支：` 行为准（目录在旧分支上时可能不同，最多再跟一次）。Err 是退回读目录的原因。
/// 例：目录在 `release/1.0`、规格分支 `main` -> `Ok((<检出根>, "main"))`。
async fn branch_read(
    base: &Path,
    repo: &Repo,
    mut branch: String,
    follow: bool,
) -> Result<(PathBuf, String), String> {
    let checkout = Checkout::of(&base.join(CLI_SPEC_SUBDIR), repo);
    for _ in 0..2 {
        match spec_source::sync(&repo.path, &checkout, &branch).await {
            Ok(Synced::Ready(_)) => {}
            Ok(Synced::NoBranch) => return Err(format!("规格分支 {branch} 不存在")),
            Ok(Synced::NoSpec) => return Err(format!("规格分支 {branch} 上没有 gsdv-spec")),
            Ok(Synced::Blocked(paths)) => {
                return Err(format!("CLI 规格检出被改动挡住：{}", paths.join(", ")));
            }
            Err(error) => return Err(format!("{error:#}")),
        }
        match crate::workflow_load::root_decl(&checkout.root).filter(|_| follow) {
            Some(own) if own != branch => branch = own,
            _ => return Ok((checkout.root.clone(), branch)),
        }
    }
    Ok((checkout.root.clone(), branch))
}

/// 拿同一工作区 CLI 检出的排他锁（阻塞到拿到）；拿不到（目录不可写）时 None，照常继续。
/// 例：两个 agent 同时 `gsdv spec graph` -> 后一个等前一个写完检出。
fn lock_cli_checkouts(base: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(base).ok()?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join(CLI_LOCK_FILE))
        .ok()?;
    // std 的排他锁：Unix 上即 flock(LOCK_EX)，Windows 上即 LockFileEx；随 file 关闭释放。
    file.lock().ok()?;
    Some(file)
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
                "target_branch": loaded.branches.steps.get(&node.id),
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
    let sources = loaded
        .sources
        .iter()
        .map(|(rel, source)| {
            let value = match source {
                Source::Branch(branch) => json!({"spec_branch": branch}),
                Source::Directory(reason) => json!({"directory": reason}),
            };
            (rel.display().to_string(), value)
        })
        .collect::<serde_json::Map<_, _>>();
    let unused_panels = loaded
        .unused_panels
        .iter()
        .map(|(repo, uuid)| {
            let panel = format!("{}{uuid}", crate::panel::refs::MARK);
            json!({"repo": repo.display().to_string(), "panel": panel})
        })
        .collect::<Vec<_>>();
    json!({
        "nodes": nodes,
        "edges": edges,
        "problems": problems,
        "lints": lints,
        "collisions": collisions,
        "errors": errors,
        "skipped": skipped,
        "unused_panels": unused_panels,
        "sources": sources,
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
