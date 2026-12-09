use super::*;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 同一进程内临时目录的序号。
static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 新建空临时目录（并行测试靠序号区分）。例：`temp("target")` -> `/tmp/gsdv-target-<pid>-<nanos>-<seq>`。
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

/// 在 `dir` 跑与用户配置隔离的 git，返回 stdout。例：`git(dir, &["rev-parse", "HEAD"])` -> `"3f2a…"`。
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// 跑一个 async 测试体。例：`run(async { … })`。
fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

/// 上游仓库（main + release/3.2）与它的本地克隆；返回 (临时根, 克隆)。
fn cloned() -> (PathBuf, PathBuf) {
    let root = temp("target-clone");
    let upstream = root.join("upstream");
    fs::create_dir_all(&upstream).unwrap();
    git(&upstream, &["init", "-q", "-b", "main"]);
    git(&upstream, &["commit", "-q", "--allow-empty", "-m", "init"]);
    git(&upstream, &["branch", "release/3.2"]);
    git(&root, &["clone", "-q", "upstream", "clone"]);
    (root.clone(), root.join("clone"))
}

/// 优先级：step 声明 > root.md 声明 > legacy > origin/HEAD。
#[test]
fn target_prefers_documents_then_legacy_then_origin_head() {
    let (root, clone) = cloned();
    run(async {
        assert_eq!(default_branch(&clone, None, None).await.unwrap(), "main");
        assert_eq!(
            default_branch(&clone, None, Some("trunk")).await.unwrap(),
            "trunk"
        );
        assert_eq!(
            default_branch(&clone, Some("develop"), Some("trunk"))
                .await
                .unwrap(),
            "develop"
        );
        assert_eq!(
            target(&clone, Some("release/3.2"), Some("develop"), Some("trunk"))
                .await
                .unwrap(),
            "release/3.2"
        );
        assert_eq!(target(&clone, None, None, None).await.unwrap(), "main");
    });
    let _ = fs::remove_dir_all(root);
}

/// 没有 remote 时报 NoDefault；手动设置 origin/HEAD 符号引用后取它指向的分支。
#[test]
fn default_branch_reads_symbolic_origin_head_only() {
    let root = temp("target-plain");
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "init"]);
    run(async {
        assert_eq!(
            default_branch(&root, None, None).await,
            Err(TargetError::NoDefault)
        );
    });
    git(
        &root,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    run(async {
        assert_eq!(default_branch(&root, None, None).await.unwrap(), "trunk");
    });
    let _ = fs::remove_dir_all(root);
}

/// ensure_local：本地已有 -> Existed；只有 origin/<b> -> 建本地分支；都没有 -> Missing。
#[test]
fn ensure_local_creates_from_origin_without_network() {
    let (root, clone) = cloned();
    run(async {
        assert_eq!(ensure_local(&clone, "main").await, Ok(Local::Existed));
        assert_eq!(
            ensure_local(&clone, "release/3.2").await,
            Ok(Local::Created)
        );
        assert_eq!(
            ensure_local(&clone, "release/3.2").await,
            Ok(Local::Existed)
        );
        assert_eq!(
            ensure_local(&clone, "nope").await,
            Err(TargetError::Missing("nope".into()))
        );
    });
    assert_eq!(
        git(&clone, &["rev-parse", "refs/heads/release/3.2"]),
        git(&clone, &["rev-parse", "refs/remotes/origin/release/3.2"])
    );
    // 不设上游、不改仓库配置。
    assert!(
        !fs::read_to_string(clone.join(".git/config"))
            .unwrap()
            .contains("release/3.2")
    );
    let _ = fs::remove_dir_all(root);
}
