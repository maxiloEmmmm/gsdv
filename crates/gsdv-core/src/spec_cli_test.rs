use super::*;
use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 同一进程内临时目录的序号。
static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 新建空临时目录（并行测试靠序号区分）。例：`temp("cli")` -> `/tmp/gsdv-cli-<pid>-<nanos>-<seq>`。
fn temp(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("gsdv-{name}-{}-{nanos}-{seq}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// 写文件（自动建父目录）。例：`write(root, "a/b.md", "x")`。
fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// `git init` 一个目录。例：`init(root, "core/a")`。
fn init(root: &Path, rel: &str) {
    let dir = root.join(rel);
    fs::create_dir_all(&dir).unwrap();
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

/// 非 git 顶层、没有顶层 spec；两个有 spec 的仓库、一个没有 spec 的仓库、一个旧格式待迁移的仓库。
fn workspace() -> PathBuf {
    let root = temp("cli-graph");
    // 顶层旧 spec 不属于任何仓库，不加载。
    write(&root, "gsdv-spec/zzzz.root.md", "");
    init(&root, "core/zettos-build");
    write(&root, "core/zettos-build/gsdv-spec/b001.root.md", "");
    write(
        &root,
        "core/zettos-build/gsdv-spec/ps/pb01.build/root.md",
        "",
    );
    write(
        &root,
        "core/zettos-build/gsdv-spec/ps/pb01.build/tb01.task-artifact.md",
        "## [x]c77e01 写入元数据\n",
    );
    init(&root, "svc/zettos-task");
    write(&root, "svc/zettos-task/gsdv-spec/t001.root.md", "");
    write(
        &root,
        "svc/zettos-task/gsdv-spec/ps/a1b2.upload/root.md",
        "",
    );
    write(
        &root,
        "svc/zettos-task/gsdv-spec/ps/a1b2.upload/c3d4.task-coord.md",
        "协同\n\n## References\n[1] zettos-build#c77e01\n[2] zettos-task#k3f9aa（前置：[1]）\n[3] ghost#a1b2c3\n",
    );
    write(
        &root,
        "svc/zettos-task/gsdv-spec/ps/a1b2.upload/e5f6.task-reader.md",
        "## [ ]k3f9aa 读取\n",
    );
    write(
        &root,
        "svc/zettos-task/gsdv-spec/ps/f7g8.other/root.md",
        "## References\n[1] zettos-build#c77e01\n",
    );
    init(&root, "svc/no-spec");
    init(&root, "old/legacy");
    write(&root, "old/legacy/gsdv-spec/root.md", "");
    root
}

/// 参数：默认 json、两种 `--format` 写法、帮助、错误。
#[test]
fn parse_args_accepts_graph_formats() {
    let args = |list: &[&str]| parse_args(list.iter().map(|s| s.to_string()));

    assert_eq!(args(&["graph"]), Ok(Some(Format::Json)));
    assert_eq!(args(&["graph", "--format", "g6"]), Ok(Some(Format::G6)));
    assert_eq!(args(&["graph", "--format=json"]), Ok(Some(Format::Json)));
    assert_eq!(args(&[]), Ok(None));
    assert_eq!(args(&["graph", "-h"]), Ok(None));
    assert!(args(&["graph", "--format", "svg"]).is_err());
    assert!(args(&["graph", "--format"]).is_err());
    assert!(args(&["draw"]).is_err());
}

/// 只读加载：顶层不是仓库也没有 spec 时照样加载各仓库；没有 spec 的跳过，旧格式记为错误；不写盘。
#[test]
fn load_works_without_top_level_repo_or_spec() {
    let root = workspace();

    let loaded = load(&root);

    let repos = loaded
        .trees
        .iter()
        .map(|tree| tree.repo_path.display().to_string())
        .collect::<Vec<_>>();
    assert_eq!(repos, ["core/zettos-build", "svc/zettos-task"]);
    assert_eq!(loaded.errors.len(), 1);
    assert_eq!(loaded.errors[0].0, PathBuf::from("old/legacy"));
    // 不迁移：旧 root.md 原样，也没有生成 .gitignore。
    assert!(root.join("old/legacy/gsdv-spec/root.md").is_file());
    assert!(!root.join("core/zettos-build/gsdv-spec/.gitignore").exists());
    let _ = fs::remove_dir_all(root);
}

/// JSON：设计 3.2 的字段；入度、递归完成、未解析条目都在。
#[test]
fn graph_json_reports_nodes_edges_and_problems() {
    let root = workspace();
    let loaded = load(&root);
    let graph = Graph::build(&loaded.trees, &loaded.repos);

    let value = graph_json(&loaded, &graph);

    let node = |id: &str| {
        value["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap()
            .clone()
    };
    let step = node("zettos-build#pb01/tb01/c77e01");
    assert_eq!(step["kind"], "step");
    assert_eq!(step["repo"], "core/zettos-build");
    assert_eq!(step["done"], true);
    assert_eq!(step["in_refs"], 2);
    assert_eq!(node("zettos-task#a1b2/c3d4")["steps"], json!([1, 2]));
    let edges = value["edges"].as_array().unwrap();
    assert!(edges.contains(&json!({
        "from": "zettos-build#pb01/tb01/c77e01",
        "to": "zettos-task#a1b2/e5f6/k3f9aa",
        "kind": "before",
        "doc": "zettos-task#a1b2/c3d4",
        "no": 1,
    })));
    assert_eq!(value["problems"][0]["target"], "ghost#a1b2c3");
    assert_eq!(value["problems"][0]["no"], 3);
    assert_eq!(value["errors"][0]["repo"], "old/legacy");
    assert_eq!(value["collisions"], json!({}));
    let _ = fs::remove_dir_all(root);
}

/// g6：输出能通过 ```g6 严格检查（无错误、无警告、布局自检无问题）；入度 > 1 红色，未解析条目为占位菱形。
#[test]
fn graph_g6_passes_strict_check_and_colors_contention() {
    let root = workspace();
    let loaded = load(&root);
    let graph = Graph::build(&loaded.trees, &loaded.repos);

    let value = graph_g6(&loaded, &graph);

    let text = serde_json::to_string_pretty(&value).unwrap();
    let report = g6::validate::check_source(&text, 0, 100, 0);
    assert_eq!(report.error, None);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    let nodes = value["data"]["nodes"].as_array().unwrap();
    let fill =
        |id: &str| nodes.iter().find(|node| node["id"] == id).unwrap()["style"]["fill"].clone();
    assert_eq!(fill("zettos-build#pb01/tb01/c77e01"), COLOR_CONTENDED);
    assert_eq!(fill("?zettos-task#a1b2/c3d4[3]"), COLOR_UNRESOLVED);
    assert_eq!(fill("zettos-task#a1b2/e5f6/k3f9aa"), COLOR_NODE);
    let _ = fs::remove_dir_all(root);
}
