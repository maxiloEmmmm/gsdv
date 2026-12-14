use super::*;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 同一进程内临时目录的序号。
static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 新建空临时目录（并行测试靠序号区分）。例：`temp("repos")` -> `/tmp/gsdv-repos-<pid>-<nanos>-<seq>`。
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

/// 建指向目录 `target` 的符号链接 `link`（Windows 要开发者模式或管理员权限）。
/// 例：`symlink_dir(root/app, root/link)` -> `root/link` 是链接。
fn symlink_dir(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(target, link).unwrap();
}

/// 在 `dir` 跑一条与用户配置隔离的 git 命令。例：`git(dir, &["init", "-q"])`。
fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// 建目录并 `git init`。例：`init(root, "core/a")`。
fn init(root: &Path, rel: &str) -> PathBuf {
    let dir = root.join(rel);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    dir
}

/// 列出发现的相对路径。例：`["core/a", "svc/b"]`。
fn rels(repos: &Repos) -> Vec<String> {
    repos
        .list
        .iter()
        .map(|repo| repo.rel.display().to_string())
        .collect()
}

/// 非 git 顶层：任意深度的仓库都被发现，命中仓库后不再深入。
#[test]
fn discover_finds_nested_repos_under_plain_root() {
    let root = temp("repos-plain");
    init(&root, "core/zettos-build");
    init(&root, "svc/deep/er/zettos-task");
    // 仓库内的嵌套仓库不扫（只有根仓库例外）。
    init(&root, "core/zettos-build/third/inner");

    let repos = discover(&root);

    assert_eq!(
        rels(&repos),
        ["core/zettos-build", "svc/deep/er/zettos-task"]
    );
    assert_eq!(repos.list[0].name, "zettos-build");
    assert_eq!(repos.list[0].path, root.join("core/zettos-build"));
    assert!(repos.collisions.is_empty());
    let _ = fs::remove_dir_all(root);
}

/// 根仓库例外：根本身记为 `rel=""`，其下的嵌套仓库照常发现。
#[test]
fn discover_keeps_root_repo_and_its_nested_repos() {
    let root = temp("repos-root");
    git(&root, &["init", "-q", "-b", "main"]);
    init(&root, "libs/shared");

    let repos = discover(&root);

    assert_eq!(rels(&repos), ["", "libs/shared"]);
    assert_eq!(repos.list[0].path, root);
    assert_eq!(
        repos.list[0].name,
        root.file_name().unwrap().to_string_lossy()
    );
    let _ = fs::remove_dir_all(root);
}

/// 隐藏目录、符号链接、SKIP_DIRS 下的仓库都不扫。
#[test]
fn discover_skips_hidden_symlinked_and_artifact_dirs() {
    let root = temp("repos-skip");
    let real = init(&root, "app");
    init(&root, ".cache/hidden");
    init(&root, "node_modules/dep");
    init(&root, "target/out");
    symlink_dir(&real, &root.join("link"));

    let repos = discover(&root);

    assert_eq!(rels(&repos), ["app"]);
    let _ = fs::remove_dir_all(root);
}

/// 链接 worktree 不算仓库；`.git` 文件指向 modules 的子模块式目录算仓库。
#[test]
fn discover_ignores_linked_worktrees() {
    let root = temp("repos-worktree");
    let main = init(&root, "main-repo");
    git(&main, &["commit", "-q", "--allow-empty", "-m", "init"]);
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            root.join("wt/k3").to_str().unwrap(),
            "-b",
            "k3",
        ],
    );
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(
        root.join("sub/.git"),
        "gitdir: ../main-repo/.git/modules/sub\n",
    )
    .unwrap();

    let repos = discover(&root);

    assert_eq!(rels(&repos), ["main-repo", "sub"]);
    let _ = fs::remove_dir_all(root);
}

/// 工作区根本身是链接 worktree 时仍算仓库。
#[test]
fn discover_counts_root_linked_worktree() {
    let base = temp("repos-root-worktree");
    let main = init(&base, "origin-repo");
    git(&main, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let wt = base.join("ws");
    git(
        &main,
        &["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "ws"],
    );

    let repos = discover(&wt);

    assert_eq!(rels(&repos), [""]);
    let _ = fs::remove_dir_all(base);
}

/// 重名进 collisions；按名查找重名报 Ambiguous，不存在报 Unknown。
#[test]
fn by_name_reports_ambiguous_and_unknown() {
    let root = temp("repos-collide");
    init(&root, "core/zettos-build");
    init(&root, "old/zettos-build");
    init(&root, "svc/zettos-task");

    let repos = discover(&root);

    assert_eq!(
        repos.collisions.get("zettos-build").unwrap(),
        &vec![
            PathBuf::from("core/zettos-build"),
            PathBuf::from("old/zettos-build")
        ]
    );
    assert_eq!(
        repos.by_name("zettos-task").unwrap().rel,
        PathBuf::from("svc/zettos-task")
    );
    let error = repos.by_name("zettos-build").unwrap_err();
    assert!(matches!(error, RepoLookupError::Ambiguous(_, ref paths) if paths.len() == 2));
    assert!(error.to_string().contains("old/zettos-build"));
    assert_eq!(
        repos.by_name("ghost").unwrap_err(),
        RepoLookupError::Unknown("ghost".into())
    );
    assert!(repos.by_rel(Path::new("svc")).is_none());
    let _ = fs::remove_dir_all(root);
}
