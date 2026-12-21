//! Per-workspace NMK storage, agent temporary directories, Git worktree removal and the one
//! check that a ledger worktree entry is still the tree it names.
pub use super::nmk_git::{git, repo_root};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Durable per-workspace directory, e.g. /ws -> ~/.gsdv/nmk/3f2a…; follows `GSDV_STORE_PATH`.
///
/// Without `GSDV_STORE_PATH` only a production entrypoint gets `~/.gsdv/nmk`; tests get `None`.
pub fn workspace_dir(workspace: &Path) -> Option<PathBuf> {
    let root = match std::env::var_os("GSDV_STORE_PATH") {
        Some(store) => Path::new(&store).parent()?.join("nmk"),
        None => crate::data::home_gsdv_dir()?.join("nmk"),
    };
    Some(root.join(workspace_hash(workspace)))
}

/// Stable short name of a workspace path, e.g. /ws -> "3f2a0c…" (16 hex digits).
pub fn workspace_hash(workspace: &Path) -> String {
    let hash = xxhash_rust::xxh3::xxh3_64(workspace.as_os_str().as_encoded_bytes());
    format!("{hash:016x}")
}

/// Private temporary directory of an agent process (exported as TMPDIR; an M's K share it),
/// e.g. m1 -> <dir>/tmp/m1.
pub fn tmp_dir(dir: &Path, agent: &str) -> PathBuf {
    dir.join("tmp").join(agent)
}

/// Delete a change's worktree, e.g. after it landed. Unfinished work is committed as wip on the
/// change's branch first, so it survives the removal; when that commit fails (index.lock, full
/// disk) the folder stays and Err says why. Example: (repo, dir, "c34") -> worktrees/c34 gone.
pub async fn remove(repo: &Path, dir: &Path, change: &str) -> Result<()> {
    let path = crate::nmk_ledger::Worktree::path_for(dir, change);
    if path.join(".git").exists()
        && let Err(error) = super::nmk_branch::wip(&path).await
    {
        log::warn!(
            "NMK keeps {change}'s worktree: its unfinished work could not be committed: {error:#}"
        );
        return Err(error.context(format!(
            "{change}'s unfinished work could not be committed as wip; the worktree stays"
        )));
    }
    let _ops = super::nmk_branch::lock_trees().await;
    if path.exists() {
        let target = path.to_string_lossy().into_owned();
        let _ = git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    let _ = git(repo, &["worktree", "prune"], &[]).await;
    Ok(())
}

/// Why a ledger worktree entry is not trusted ([`check`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeProblem {
    /// Its folder or the K's cwd in it does not exist, e.g. "/…/worktrees/k3: No such file or
    /// directory (os error 2)".
    Missing(String),
    /// The folder exists but is not the repository's worktree on the expected branch, e.g.
    /// "/…/worktrees/k3: on nmk/c9, not nmk/c3".
    Wrong(String),
}

impl TreeProblem {
    /// The reason in words, e.g. Missing("/…/k3: No such file …") -> "/…/k3: No such file …".
    pub fn reason(&self) -> &str {
        match self {
            Self::Missing(reason) | Self::Wrong(reason) => reason,
        }
    }
}

/// The one check of a ledger worktree entry: its folder and cwd exist, the folder is a worktree
/// root of `repo` and, when `branch` is given, it is on that branch, e.g. before a K is told
/// where it is.
/// Example: (repo, c3 tree deleted by hand, "nmk/main/c3") -> Err(Missing(…)); (repo, c3 tree
/// on nmk/main/c3, "nmk/main/c3") -> Ok.
pub async fn check(
    repo: &Path,
    tree: &crate::nmk_ledger::Worktree,
    branch: Option<&str>,
) -> Result<(), TreeProblem> {
    for dir in [&tree.path, &tree.cwd] {
        match tokio::fs::metadata(dir).await {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                return Err(TreeProblem::Wrong(format!(
                    "{} is not a directory",
                    dir.display()
                )));
            }
            Err(error) => {
                return Err(TreeProblem::Missing(format!("{}: {error}", dir.display())));
            }
        }
    }
    let wrong = |what: &str| TreeProblem::Wrong(format!("{}: {what}", tree.path.display()));
    let top = git(&tree.path, &["rev-parse", "--show-toplevel"], &[])
        .await
        .map_err(|error| wrong(&format!("{error:#}")))?;
    if canonical(Path::new(&top)).await != canonical(&tree.path).await {
        return Err(wrong(&format!("its worktree root is {top}")));
    }
    if common_dir(&tree.path).await != common_dir(repo).await {
        return Err(wrong(&format!("not a worktree of {}", repo.display())));
    }
    if let Some(branch) = branch {
        let current = super::nmk_trunk::current_branch(&tree.path)
            .await
            .map_err(|error| wrong(&format!("{error:#}")))?;
        if current.as_deref() != Some(branch) {
            let on = current.unwrap_or_else(|| "a detached HEAD".to_owned());
            return Err(wrong(&format!("on {on}, not {branch}")));
        }
    }
    Ok(())
}


/// The repository's shared git directory, resolved, or None when git cannot tell.
/// Example: a linked worktree of /ws -> Some("/ws/.git"); /ws itself -> Some("/ws/.git").
async fn common_dir(dir: &Path) -> Option<PathBuf> {
    let out = git(dir, &["rev-parse", "--git-common-dir"], &[])
        .await
        .ok()?;
    Some(canonical(&dir.join(out)).await)
}

/// The path with symlinks resolved, or as given when it cannot be resolved.
/// Example: /tmp/x on macOS -> /private/tmp/x.
pub async fn canonical(path: &Path) -> PathBuf {
    tokio::fs::canonicalize(path)
        .await
        .unwrap_or_else(|_| path.to_owned())
}
