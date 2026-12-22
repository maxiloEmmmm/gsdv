//! The checkouts of `--cmd` runs, `<nmk dir>/runs/<repo-key>/r<id>`: the one place that creates
//! them, removes them after the run, and clears what a killed gsdv left behind.
//!
//! A run holds an exclusive file lock on `r<id>.lock` beside its checkout from before the checkout
//! exists until it is gone. The kernel drops the lock with the process that held it, `kill -9`
//! included, so a free (or missing) lock says for certain that nobody runs there: another gsdv on
//! the same workspace, or a closed session of this one still ending its run, holds theirs. The
//! same ID ends the `GSDV_NMK_PROC` marker of the run's processes.
use crate::{nmk_git, nmk_procs};
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};

/// Process marker name of every `--cmd` run, as an agent's ID is of its processes.
const MARKER: &str = "verify";

/// The candidate checked out in a detached worktree of its own, removed after the run. No pool
/// and no cap: every run starts at once (the disk guard pauses NMK if space runs out).
pub struct Checkout {
    /// Repository the worktree belongs to, e.g. `/w/svc`.
    repo: PathBuf,
    /// Root of the detached worktree, e.g. `<nmk dir>/runs/svc-1f2e3d4c/r9c1f…`.
    pub tree: PathBuf,
    /// Marker of the processes started in it, e.g. "3f2a…/verify/0000…9c1f…".
    pub marker: String,
    /// The held `r<id>.lock`: the run is alive while this is open.
    _lock: File,
}

impl Checkout {
    /// Check the candidate out in a new directory of the repository's runs; its ignored files
    /// are the shared checkout's build state, cloned copy-on-write ([`crate::nmk_seed`]).
    /// Example: three parallel runs of svc use three runs/svc-…/r<random> directories.
    pub async fn take(
        workspace: &Path,
        repo: &Path,
        repo_key: &str,
        candidate: &str,
        base: &Path,
    ) -> Result<Self> {
        let runs = base.join("runs").join(repo_key);
        let id = rand::random::<u64>();
        let tree = runs.join(format!("r{id:016x}"));
        let tree_path = tree.to_str().context("checkout path is not UTF-8")?;
        tokio::fs::create_dir_all(&runs).await?;
        let lock = lock_new(&tree)?;
        let checkout = Self {
            repo: repo.to_owned(),
            tree: tree.clone(),
            marker: nmk_procs::marker(workspace, MARKER, id.into()),
            _lock: lock,
        };
        let added = nmk_git::git(
            repo,
            &["worktree", "add", "--detach", tree_path, candidate],
            &[],
        )
        .await;
        if let Err(error) = added {
            checkout.remove().await;
            return Err(error);
        }
        crate::nmk_seed::seed(repo, &tree).await;
        Ok(checkout)
    }

    /// Remove the worktree and its git record, whatever the run's outcome, then let go of its
    /// lock. Example: after the last case -> runs/svc-…/r9c1f… and its .lock are gone.
    pub async fn remove(self) {
        remove(Some(&self.repo), &self.tree).await;
    }
}

/// Create `<tree>.lock` already locked: it is locked under another name first, so nobody ever
/// sees the lock of a starting run free. Example: runs/svc-…/r9c1f… -> runs/svc-…/r9c1f….lock.
fn lock_new(tree: &Path) -> Result<File> {
    let new = tree.with_extension("lock.new");
    let file = File::create(&new)?;
    file.lock()?;
    std::fs::rename(&new, tree.with_extension("lock"))?;
    Ok(file)
}

/// Whether a run holds the lock of `tree`. Example: the gsdv running there was killed -> false;
/// no lock file -> false.
fn is_live(tree: &Path) -> bool {
    File::open(tree.with_extension("lock"))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// Delete one checkout with its record in `repo`, its `.tmp` and its lock file. `--force` twice
/// also takes one whose `worktree add` was cut short. Example: (/w/svc, runs/svc-…/r9c1f…) ->
/// none of the three is left and `git worktree list` does not name it.
async fn remove(repo: Option<&Path>, tree: &Path) {
    let path = tree.to_string_lossy();
    let args = ["worktree", "remove", "--force", "--force", &path];
    let removed = match repo {
        Some(repo) => nmk_git::git(repo, &args, &[]).await.is_ok(),
        None => false,
    };
    if !removed {
        let _ = tokio::fs::remove_dir_all(tree).await;
        if let Some(repo) = repo {
            let _ = nmk_git::git(repo, &["worktree", "prune"], &[]).await;
        }
    }
    let _ = tokio::fs::remove_dir_all(tree.with_extension("tmp")).await;
    let _ = tokio::fs::remove_file(tree.with_extension("lock")).await;
}

/// Every checkout under `<base>/runs` nobody runs in (blocking directory reads), by any of its
/// files. Example: r1 locked by a running gsdv, r2 and r2.tmp left by a killed one -> [r2].
fn orphans(base: &Path) -> Vec<PathBuf> {
    let entries = |dir: &Path| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect::<Vec<_>>()
    };
    let trees: BTreeSet<PathBuf> = entries(&base.join("runs"))
        .iter()
        .flat_map(|repo| entries(repo))
        // A lock not yet under its name belongs to a run that is starting.
        .filter(|path| !path.to_string_lossy().ends_with(".lock.new"))
        .map(|path| path.with_extension(""))
        .collect();
    trees.into_iter().filter(|tree| !is_live(tree)).collect()
}

/// The git directory a checkout belongs to, from its `.git` file. Example: "gitdir:
/// /w/svc/.git/worktrees/r9c1f…" -> /w/svc/.git; no checkout there, or its repository is gone ->
/// None.
async fn git_dir(tree: &Path) -> Option<PathBuf> {
    let link = tokio::fs::read_to_string(tree.join(".git")).await.ok()?;
    let record = Path::new(link.trim().strip_prefix("gitdir: ")?);
    let dir = record.parent()?.parent()?;
    dir.is_dir().then(|| dir.to_owned())
}

/// End the processes of `workspace`'s `--cmd` runs nobody waits for any more, e.g. after gsdv was
/// killed during `cargo test` -> cargo and all it started are gone; the runs of another gsdv go on.
pub async fn stop_orphans(workspace: &Path) {
    let prefix = nmk_procs::agent_prefix(workspace, MARKER);
    // Processes first, locks after: a run takes its lock before it starts a process, so one that
    // starts meanwhile is never taken for an orphan.
    let markers = nmk_procs::markers(prefix).await;
    let Some(base) = crate::nmk_worktree::workspace_dir(workspace) else {
        return;
    };
    let stop = crate::task::spawn_blocking(move || {
        let repos: Vec<PathBuf> = std::fs::read_dir(base.join("runs"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        markers
            .into_iter()
            .filter(|marker| {
                // The ID is the low half of the marker's 32 hex digits.
                let id = &marker[marker.len().saturating_sub(16)..];
                !repos
                    .iter()
                    .any(|repo| is_live(&repo.join(format!("r{id}"))))
            })
            .collect()
    })
    .await
    .unwrap_or_default();
    nmk_procs::stop_marked(stop, Vec::new()).await;
}

/// Delete the checkouts of `workspace` nobody runs in, with their git records; call it once their
/// processes are gone ([`stop_orphans`]). Example: a gsdv killed during three runs -> runs/svc-…/
/// is empty and `git worktree list` in svc names none of them.
pub async fn remove_orphans(workspace: &Path) {
    let Some(base) = crate::nmk_worktree::workspace_dir(workspace) else {
        return;
    };
    let trees = crate::task::spawn_blocking(move || orphans(&base))
        .await
        .unwrap_or_default();
    for tree in trees {
        remove(git_dir(&tree).await.as_deref(), &tree).await;
    }
}
