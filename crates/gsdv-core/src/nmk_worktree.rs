//! Per-workspace NMK storage, worker temporary directories and Git worktree removal.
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

/// Private temporary directory of a worker, e.g. k2 -> <dir>/tmp/k2 (exported as TMPDIR).
pub fn tmp_dir(dir: &Path, worker: &str) -> PathBuf {
    dir.join("tmp").join(worker)
}

/// Maximum live worktrees per workspace, e.g. `GSDV_NMK_MAX_WORKTREES=3` -> 3 (default 6).
pub fn max_worktrees() -> usize {
    std::env::var("GSDV_NMK_MAX_WORKTREES")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .filter(|max| *max > 0)
        .unwrap_or(6)
}

/// Delete a worker's worktree and TMPDIR, e.g. after parking k4. Unfinished work
/// is committed as wip on the change's branch first, so it survives the removal; when that
/// commit fails (index.lock, full disk) the folder stays and Err says why (G4=b), e.g. a
/// later switch of the same K reuses the folder in place.
pub async fn remove(repo: &Path, dir: &Path, worker: &str) -> Result<()> {
    let path = dir.join("worktrees").join(worker);
    if path.join(".git").exists()
        && let Err(error) = super::nmk_branch::wip(&path).await
    {
        log::warn!(
            "NMK keeps {worker}'s worktree: its unfinished work could not be committed: {error:#}"
        );
        return Err(error.context(format!(
            "{worker}'s unfinished work could not be committed as wip; the worktree stays"
        )));
    }
    let _ops = super::nmk_branch::lock_trees().await;
    if path.exists() {
        let target = path.to_string_lossy().into_owned();
        let _ = git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    let _ = tokio::fs::remove_dir_all(tmp_dir(dir, worker)).await;
    let _ = git(repo, &["worktree", "prune"], &[]).await;
    Ok(())
}
