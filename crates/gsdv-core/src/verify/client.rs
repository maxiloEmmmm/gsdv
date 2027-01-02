//! What a K asks the running gsdv about the test machines: `gsdv verify --as kNN run … --machine M` hands
//! the tests in, `borrow`, `extend` and `return` are about a machine for itself. gsdv queues, takes the
//! machine, runs, gives it back and mails what came of it ([`crate::workspace`]'s queue).
use super::{By, leases, scene::Scene};
use crate::lease::Claims;
use crate::nmk_cli::{Command, TestCode};
use crate::nmk_git;
use crate::nmk_ledger::{Normal, Written};
use crate::nmk_socket::{CallFlags, call};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

/// The machines a K has borrowed as one job, as gsdv tells it.
#[derive(Serialize, Deserialize)]
pub(crate) struct Lent {
    /// The job, e.g. "t13".
    pub(crate) job: String,
    /// The place, e.g. "lab1".
    pub(crate) place: String,
    /// What the machines were asked for as, e.g. ["x86"].
    pub(crate) wanted: Vec<String>,
    /// What the K has of the machine under test.
    pub(crate) takes: Claims,
    /// Who holds it in the lease, e.g. "ws/gsdv/t13".
    pub(crate) holder: String,
    /// Minutes left.
    pub(crate) minutes: u64,
    /// What the K said it wants to run there.
    pub(crate) code: Option<TestCode>,
    /// Where that was built, as the folder a run is given; None: nothing was to be built.
    pub(crate) prepared: Option<PathBuf>,
}

/// Ask gsdv as K `k`; the answer is text. Example: (k13, return t13) -> "t13：gsdv 在还 lab1，…".
pub(super) fn say(k: &str, command: Command) -> Result<String, String> {
    let value = ask(k, command, false)?;
    Ok(value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned))
}

/// Ask gsdv as K `k`, for text or JSON.
fn ask(k: &str, command: Command, json: bool) -> Result<serde_json::Value, String> {
    let as_k = Some(k.to_owned());
    call(command, CallFlags { as_k, json }).map_err(|error| format!("{error:#}"))
}

/// What K `k` has borrowed as `job`. Example: t13 -> lab1 until …; t99 -> Err.
pub(super) fn lent(k: &str, job: &str) -> Result<Lent, String> {
    let value = ask(k, Command::Borrowed { job: job.into() }, true)?;
    serde_json::from_value(value).map_err(|error| error.to_string())
}

/// Tell gsdv, while the file returned is open, that something runs on the borrowed machine: it does
/// not take it back meanwhile.
pub(super) fn in_use(workspace: &Path, lent: &Lent) -> Result<File, String> {
    let nmk = crate::nmk_worktree::workspace_dir(workspace).ok_or("no store")?;
    Scene::of(&nmk, &lent.job)
        .use_borrowed()
        .map_err(|error| format!("{}: {error}", lent.job))
}

/// The commit that is checked out in `dir`, whose tree is `tree`, with the tests to run.
pub(super) async fn code(dir: &Path, tree: String, tests: Vec<String>) -> Result<TestCode, String> {
    let head = nmk_git::git(dir, &["rev-parse", "HEAD"], &[]).await;
    let commit = head.map_err(|error| format!("{error:#}"))?;
    Ok(TestCode {
        commit,
        tree,
        tests,
    })
}

/// The commit before the one in `dir`, which is broken on purpose; `tree` is the broken one's.
/// Example: 3f2a9c1 on 9f1e2a -> 9f1e2a; the first commit, or one that changes nothing -> Err.
pub(super) async fn normal(dir: &Path, tree: &str) -> Result<Normal, String> {
    let of = |what: &'static str| async move {
        let found = nmk_git::git(dir, &["rev-parse", "--verify", what], &[]).await;
        found.map_err(|_| "前面没有提交，不知道正常的是哪份".to_owned())
    };
    let normal = Normal {
        commit: of("HEAD^").await?,
        tree: of("HEAD^^{tree}").await?,
        prepared: None,
    };
    if normal.tree == tree {
        return Err(
            "这个提交和前一个的代码一样，没有改坏什么：把改坏的提交成一个提交，再交".into(),
        );
    }
    Ok(normal)
}

/// What the scripts of `tests` say of them, where gsdv runs them its own way; of the workspace's own tests only the K
/// says it. Example: tasks.sh with `# needs: x86` -> {tasks: needs [x86]}; By::Own -> {}.
pub(super) async fn written(
    by: By,
    dir: &Path,
    tests: &[String],
) -> Result<BTreeMap<String, Written>, String> {
    match by {
        By::Own => Ok(BTreeMap::new()),
        By::Gsdv => super::scripts::written(dir, tests).await,
    }
}

/// The change in whose worktree `dir` is (blocking). Example: <nmk dir>/worktrees/c34/src -> "c34"; the
/// repository's own checkout -> Err.
pub(super) fn change(workspace: &Path, dir: &Path) -> Result<String, String> {
    let nmk = crate::nmk_worktree::workspace_dir(workspace).ok_or("no store")?;
    // `dir` is without symlinks already, as the current directory is.
    let trees = nmk.join("worktrees");
    let trees = std::fs::canonicalize(&trees).unwrap_or(trees);
    let inside = dir.strip_prefix(&trees).ok();
    let change = inside.and_then(|inside| inside.components().next());
    let change = change.map(|change| change.as_os_str().to_string_lossy().into_owned());
    change.ok_or_else(|| {
        format!(
            "{} 不在变更的 worktree 里：到 `worktree C` 给的目录提交，再在那里跑",
            dir.display()
        )
    })
}

/// Err when the workspace has no machines to queue for.
pub(super) fn has_machines(workspace: &Path) -> Result<(), String> {
    leases::chosen(workspace).map(|_| ())
}
