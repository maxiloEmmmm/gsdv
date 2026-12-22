//! Per-workspace NMK storage, agent temporary directories and Git worktree removal.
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

/// The path with symlinks resolved, or as given when it cannot be resolved.
/// Example: /tmp/x on macOS -> /private/tmp/x.
pub async fn canonical(path: &Path) -> PathBuf {
    tokio::fs::canonicalize(path)
        .await
        .unwrap_or_else(|_| path.to_owned())
}
