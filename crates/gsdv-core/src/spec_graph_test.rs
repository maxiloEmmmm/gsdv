use super::*;
use crate::spec_cli::load;
use crate::spec_refs::LintError;
use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 同一进程内临时目录的序号。
static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 新建空临时目录（并行测试靠序号区分）。例：`temp("graph")` -> `/tmp/gsdv-graph-<pid>-<nanos>-<seq>`。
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

/// `git init` 一个目录并写仓库 root.md。例：`repo(root, "core/a", "b001", "")`。
fn repo(root: &Path, rel: &str, id: &str, root_md: &str) -> PathBuf {
    let dir = root.join(rel);
    fs::create_dir_all(dir.join("gsdv-spec")).unwrap();
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
    fs::write(dir.join(format!("gsdv-spec/{id}.root.md")), root_md).unwrap();
    dir
}

/// 写 project root.md。例：`project(repo, "a1b2", "upload", "")` -> `…/ps/a1b2.upload`。
fn project(repo: &Path, id: &str, name: &str, root_md: &str) -> PathBuf {
    let dir = repo.join(format!("gsdv-spec/ps/{id}.{name}"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("root.md"), root_md).unwrap();
    dir
}

/// 写 task 文件。例：`task(project, "c3d4", "coord", "…")` -> `c3d4.task-coord.md`。
fn task(project: &Path, id: &str, name: &str, content: &str) {
    fs::write(project.join(format!("{id}.task-{name}.md")), content).unwrap();
}

/// 贯穿示例：非 git 顶层，两个仓库，协同 task 引用两个仓库的 step，另一个 project 把整个 task 当部分。
fn zettos() -> (PathBuf, Graph, Repos) {
    let root = temp("graph-zettos");
    let build = repo(&root, "core/zettos-build", "b001", "构建仓库\n");
    let pb = project(&build, "pb01", "build", "");
    task(
        &pb,
        "tb01",
        "artifact",
        "产物\n\n## [x]c77e01 写入元数据\n\n## [ ]d88e02 另一个\n### References\n[1] zettos-task#k3f9aa\n",
    );
    let svc = repo(&root, "svc/zettos-task", "t001", "目标分支：develop\n");
    let upload = project(&svc, "a1b2", "upload", "");
    task(
        &upload,
        "c3d4",
        "coord",
        "意图：upload-retry\n协同 [1][2][3]\n\n## References\n[1] zettos-build#c77e01 — 产物\n[2] zettos-task#k3f9aa（前置：[1]）\n[3] ghost#a1b2c3\n",
    );
    task(
        &upload,
        "e5f6",
        "reader",
        "## [ ]k3f9aa 读取元数据\n目标分支：release/3.2\n",
    );
    project(
        &svc,
        "f7g8",
        "release",
        "## References\n[1] zettos-build#pb01/tb01/d88e02\n[2] zettos-task#a1b2/e5f6（前置：[1]）\n",
    );
    let loaded = load(&root);
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    let graph = Graph::build(&loaded.trees, &loaded.repos);
    (root, graph, loaded.repos)
}

/// 节点、层级、引用、前置边与入度按引用写法建立；未解析条目单独列出。
#[test]
fn build_links_parts_across_repos() {
    let (root, graph, _) = zettos();
    let coord = graph.find("zettos-task#a1b2/c3d4").unwrap();
    let c77 = graph.find("zettos-build#pb01/tb01/c77e01").unwrap();
    let k3f = graph.find("zettos-task#a1b2/e5f6/k3f9aa").unwrap();

    assert_eq!(graph.nodes.len(), 9);
    assert_eq!(graph.parts(coord), [c77, k3f]);
    assert_eq!(graph.in_refs(c77), 1);
    assert_eq!(graph.referrers(k3f), [coord]);
    assert!(graph.edges.contains(&Edge {
        from: c77,
        to: k3f,
        kind: EdgeKind::Before,
        doc: Some(coord),
        no: Some(1),
    }));
    assert_eq!(graph.unresolved.len(), 1);
    assert_eq!(graph.unresolved[0].no, 3);
    assert!(matches!(
        graph.unresolved[0].reason,
        RefError::Repo(RepoLookupError::Unknown(_))
    ));
    // Older `目标分支：` lines are only import input for gsdv's settings.
    assert_eq!(
        graph.legacy_step_branches.get(&graph.nodes[k3f].id),
        Some(&"release/3.2".to_owned())
    );
    assert_eq!(
        graph.legacy_repo_branches.get(Path::new("svc/zettos-task")),
        Some(&"develop".to_owned())
    );
    assert!(graph.legacy_repos.contains(Path::new("svc/zettos-task")));
    // step 列了部分：lint 报错，图里不加边。
    assert_eq!(
        graph.lints,
        [DocLint {
            doc: "zettos-build#pb01/tb01/d88e02".into(),
            error: LintError::StepListsPart(1),
        }]
    );
    let d88 = graph.find("zettos-build#pb01/tb01/d88e02").unwrap();
    assert!(graph.parts(d88).is_empty());
    let _ = fs::remove_dir_all(root);
}

/// resolve 接受短 step ID、全路径、task、project；未知仓库与不存在的节点报错。
#[test]
fn resolve_accepts_every_reference_shape() {
    let (root, graph, repos) = zettos();
    let id = |text: &str| {
        graph
            .resolve(&repos, text)
            .map(|i| graph.nodes[i].id.clone())
    };

    assert_eq!(
        id("zettos-build#c77e01").unwrap(),
        "zettos-build#pb01/tb01/c77e01"
    );
    assert_eq!(
        id("zettos-task#a1b2/e5f6/k3f9aa").unwrap(),
        "zettos-task#a1b2/e5f6/k3f9aa"
    );
    assert_eq!(
        id("zettos-task#a1b2/e5f6").unwrap(),
        "zettos-task#a1b2/e5f6"
    );
    assert_eq!(id("zettos-task#a1b2").unwrap(), "zettos-task#a1b2");
    assert_eq!(
        id("zettos-task#zzzz"),
        Err(RefError::NoNode("zettos-task#zzzz".into()))
    );
    assert_eq!(id("zettos-task/docs/x.md"), Err(RefError::NotPart));
    assert!(matches!(id("nope#a1b2"), Err(RefError::Repo(_))));
    let _ = fs::remove_dir_all(root);
}

/// 递归完成与进度：协同 task 的部分一半勾选 -> 未完成、(1, 2)；勾上另一半 -> 完成。
#[test]
fn done_and_progress_follow_parts() {
    let (root, mut graph, _) = zettos();
    let coord = graph.find("zettos-task#a1b2/c3d4").unwrap();
    let k3f = graph.find("zettos-task#a1b2/e5f6/k3f9aa").unwrap();

    assert!(!graph.done(coord));
    assert_eq!(graph.progress(coord), (1, 2));
    graph.nodes[k3f].checked = true;
    assert!(graph.done(coord));
    assert_eq!(graph.progress(coord), (2, 2));
    let build = graph.find("zettos-build#pb01").unwrap();
    assert!(!graph.done(build));
    graph.nodes.iter_mut().for_each(|node| node.checked = true);
    assert!(graph.done(build));
    let _ = fs::remove_dir_all(root);
}

/// 等待集合：step 自己的前置，加上它所在 task 被当作部分时的前置。
#[test]
fn waits_inherit_through_parent_parts() {
    let (root, graph, _) = zettos();
    let k3f = graph.find("zettos-task#a1b2/e5f6/k3f9aa").unwrap();
    let c77 = graph.find("zettos-build#pb01/tb01/c77e01").unwrap();
    let d88 = graph.find("zettos-build#pb01/tb01/d88e02").unwrap();
    let coord = graph.find("zettos-task#a1b2/c3d4").unwrap();
    let release = graph.find("zettos-task#f7g8").unwrap();

    let mut waits = graph.waits(k3f);
    waits.sort_by_key(|wait| wait.from);

    assert_eq!(
        waits,
        [
            Wait {
                from: c77,
                doc: coord,
                no: 1
            },
            Wait {
                from: d88,
                doc: release,
                no: 1
            },
        ]
    );
    assert!(graph.waits(c77).is_empty());
    let _ = fs::remove_dir_all(root);
}

/// 意图：step 没写时沿唯一引用方找到协同 task 的意图。
#[test]
fn intent_follows_unique_referrer() {
    let (root, graph, _) = zettos();
    let k3f = graph.find("zettos-task#a1b2/e5f6/k3f9aa").unwrap();
    let d88 = graph.find("zettos-build#pb01/tb01/d88e02").unwrap();

    assert_eq!(graph.intent(k3f), Some("upload-retry"));
    assert_eq!(graph.intent(d88), None);
    let _ = fs::remove_dir_all(root);
}

/// 重名仓库、仓库内重复 step ID、引用环、菱形、入度 > 1。
fn tangled() -> (PathBuf, Graph, Repos) {
    let root = temp("graph-tangled");
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
    for rel in ["a/x", "b/x"] {
        let dir = repo(&root, rel, "x001", "");
        project(&dir, "q001", "same", "");
    }
    let dup = repo(&root, "dup", "d000", "");
    let core = project(&dup, "p001", "core", "");
    task(
        &core,
        "t001",
        "a",
        "引言\n\n## [x]s00001 one\n\n## References\n[1] dup#p001/t002\n",
    );
    task(
        &core,
        "t002",
        "b",
        "意图：loop\n\n## [x]s00001 two\n\n## References\n[1] dup#p001/t001\n",
    );
    task(
        &core,
        "t004",
        "c",
        "意图：nope\n\n## References\n[1] dup#p001/t001/s00001\n",
    );
    task(
        &core,
        "t005",
        "d",
        "## References\n[1] dup#p001/t001/s00001\n",
    );
    let diamond = project(
        &dup,
        "p002",
        "diamond",
        "## References\n[1] dup#p002/t003\n",
    );
    task(&diamond, "t003", "e", "## [x]s00003 done\n");
    let loaded = load(&root);
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    let graph = Graph::build(&loaded.trees, &loaded.repos);
    (root, graph, loaded.repos)
}

/// 重名仓库按 `名@路径` 区分节点，按名引用报歧义；仓库内重复 step ID 按短 ID 引用报歧义。
#[test]
fn resolve_reports_ambiguity_instead_of_guessing() {
    let (root, graph, repos) = tangled();

    assert!(graph.find("x@a/x#q001").is_some());
    assert!(graph.find("x@b/x#q001").is_some());
    assert!(matches!(
        graph.resolve(&repos, "x#q001"),
        Err(RefError::Repo(RepoLookupError::Ambiguous(_, _)))
    ));
    assert_eq!(
        graph.resolve(&repos, "dup#s00001"),
        Err(RefError::AmbiguousStep(vec![
            "dup#p001/t001/s00001".into(),
            "dup#p001/t002/s00001".into()
        ]))
    );
    assert!(graph.resolve(&repos, "dup#p001/t002/s00001").is_ok());
    let _ = fs::remove_dir_all(root);
}

/// 引用环：遍历保护让它结束并视为未完成；菱形（既是子节点又是部分）照常完成。
#[test]
fn done_terminates_on_cycles_and_handles_diamonds() {
    let (root, graph, _) = tangled();
    let t001 = graph.find("dup#p001/t001").unwrap();
    let t002 = graph.find("dup#p001/t002").unwrap();
    let diamond = graph.find("dup#p002").unwrap();

    assert!(!graph.done(t001));
    assert!(!graph.done(t002));
    assert_eq!(graph.progress(t001), (2, 2));
    assert!(graph.done(diamond));
    assert!(graph.waits(t001).is_empty());
    let _ = fs::remove_dir_all(root);
}

/// 入度 > 1 如实给出；意图不沿多引用方走，改走层级。
#[test]
fn contended_step_keeps_in_degree_and_skips_referrer_chain() {
    let (root, graph, _) = tangled();
    let s1 = graph.find("dup#p001/t001/s00001").unwrap();

    assert_eq!(graph.in_refs(s1), 2);
    assert_eq!(graph.intent(s1), Some("loop"));
    let _ = fs::remove_dir_all(root);
}

/// 没有子节点也没有部分的 project 不算完成（「有工作」才可能完成）。
#[test]
fn empty_project_is_not_done() {
    let tree = WorkflowTree {
        projects: vec![crate::workflow::WorkflowProjectNode {
            id: "p001".into(),
            key: "p001.empty".into(),
            label: "empty".into(),
            root_path: PathBuf::from("gsdv-spec/ps/p001.empty/root.md"),
            content: String::new(),
            tasks: Vec::new(),
        }],
        ..WorkflowTree::default()
    };
    let repos = Repos {
        list: vec![crate::workspace_repos::Repo {
            rel: PathBuf::new(),
            name: "r".into(),
            path: PathBuf::from("/w/r"),
        }],
        by_name: [("r".to_owned(), vec![0])].into(),
        collisions: Default::default(),
    };

    let graph = Graph::build([&tree], &repos);

    assert!(!graph.done(graph.find("r#p001").unwrap()));
}

/// 不属于任何仓库的树不进图，记进 skipped。
#[test]
fn build_skips_trees_outside_repos() {
    let tree = WorkflowTree {
        repo_path: PathBuf::from("nowhere"),
        ..WorkflowTree::default()
    };

    let graph = Graph::build([&tree], &Repos::default());

    assert_eq!(graph.skipped, [PathBuf::from("nowhere")]);
    assert!(graph.nodes.is_empty());
}
