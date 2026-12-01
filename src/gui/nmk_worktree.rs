//! Private git worktrees for workers and the deterministic merge into the shared checkout.
//!
//! The shared checkout is never committed to. A snapshot commit is built with a
//! throwaway index, workers branch from it in detached worktrees, and each result
//! is applied back as a patch only when it applies cleanly.
use super::nmk_model::{NmkMergeStatus, NmkWorktree};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Identity for commits gsdv makes inside worker worktrees.
const GIT_IDENTITY: [&str; 4] = [
    "-c",
    "user.name=gsdv nmk",
    "-c",
    "user.email=gsdv-nmk@localhost",
];

/// Ref that keeps the latest snapshot reachable, so `git gc` cannot drop a worker's base.
const SNAPSHOT_REF: &str = "refs/gsdv-nmk/snapshot";

/// Durable per-workspace directory, e.g. /ws -> ~/.gsdv/nmk/3f2a…; follows `GSDV_STORE_PATH`.
pub(crate) fn workspace_dir(workspace: &Path) -> Option<PathBuf> {
    let root = match std::env::var_os("GSDV_STORE_PATH") {
        Some(store) => Path::new(&store).parent()?.join("nmk"),
        None => crate::home::home_dir()?.join(".gsdv").join("nmk"),
    };
    let hash = xxhash_rust::xxh3::xxh3_64(workspace.as_os_str().as_encoded_bytes());
    Some(root.join(format!("{hash:016x}")))
}

/// Maximum live worktrees per workspace, e.g. `GSDV_NMK_MAX_WORKTREES=3` -> 3 (default 6).
pub(crate) fn max_worktrees() -> usize {
    std::env::var("GSDV_NMK_MAX_WORKTREES")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .filter(|max| *max > 0)
        .unwrap_or(6)
}

/// Whether workers get private worktrees, e.g. `GSDV_NMK_WORKTREES=0` -> false.
pub(crate) fn enabled() -> bool {
    std::env::var("GSDV_NMK_WORKTREES").map_or(true, |value| value.trim() != "0")
}

/// Run git and return trimmed stdout, e.g. `rev-parse HEAD` -> "3f2a…".
async fn git(dir: &Path, args: &[&str], envs: &[(&str, &Path)]) -> Result<String> {
    let mut command = Command::new("git");
    command.args(args).current_dir(dir).kill_on_drop(true);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().await.context("run git")?;
    if !output.status.success() {
        bail!(
            "git {}: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Top of the repository holding `workspace`, e.g. /ws/app -> Some(/ws); a plain folder -> None.
pub(crate) async fn repo_root(workspace: &Path) -> Option<PathBuf> {
    git(workspace, &["rev-parse", "--show-toplevel"], &[])
        .await
        .ok()
        .map(PathBuf::from)
}

/// Commit the shared checkout's working tree without touching its index or HEAD.
/// Example: uncommitted edits in /ws -> a commit on top of HEAD that includes them.
pub(crate) async fn snapshot(repo: &Path, scratch: &Path) -> Result<String> {
    tokio::fs::create_dir_all(scratch).await?;
    let index = scratch.join(format!("snapshot-{:016x}.index", rand::random::<u64>()));
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let head = git(repo, &["rev-parse", "--verify", "-q", "HEAD"], &[])
        .await
        .ok();
    let result = async {
        if head.is_some() {
            git(repo, &["read-tree", "HEAD"], &envs).await?;
        }
        // Respect .gitignore so build output and caches stay out of the snapshot.
        git(repo, &["add", "-A"], &envs).await?;
        let tree = git(repo, &["write-tree"], &envs).await?;
        // Chain snapshots so a conflict merge uses the previous snapshot as its merge base;
        // with HEAD as the base, unrelated edits between two snapshots would conflict.
        let previous = git(repo, &["rev-parse", "--verify", "-q", SNAPSHOT_REF], &[])
            .await
            .ok()
            .or(head);
        let mut args = vec!["commit-tree", tree.as_str(), "-m", "gsdv nmk snapshot"];
        if let Some(parent) = previous.as_deref() {
            args.extend(["-p", parent]);
        }
        let mut full = GIT_IDENTITY.to_vec();
        full.extend(args);
        let commit = git(repo, &full, &[]).await?;
        git(repo, &["update-ref", SNAPSHOT_REF, &commit], &[]).await?;
        Ok(commit)
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    result
}

/// Create or reset a worker's worktree at `snapshot`, e.g. k2 -> <dir>/worktrees/k2.
/// Reset keeps ignored files (dependency folders) so warm caches survive between assignments.
pub(crate) async fn prepare(
    repo: &Path,
    dir: &Path,
    worker: &str,
    snapshot: &str,
    subdir: &Path,
) -> Result<NmkWorktree> {
    let path = dir.join("worktrees").join(worker);
    if path.join(".git").exists() {
        // An abandoned conflict resolution would block checkout; a new assignment starts clean.
        let _ = git(&path, &["merge", "--abort"], &[]).await;
        git(&path, &["checkout", "--detach", "-f", snapshot], &[]).await?;
        git(&path, &["clean", "-fd"], &[]).await?;
    } else {
        tokio::fs::create_dir_all(dir.join("worktrees")).await?;
        let target = path.to_string_lossy().into_owned();
        // A stale registration from a deleted folder would block `worktree add`.
        let _ = git(repo, &["worktree", "prune"], &[]).await;
        git(
            repo,
            &["worktree", "add", "--detach", &target, snapshot],
            &[],
        )
        .await?;
    }
    Ok(NmkWorktree {
        cwd: path.join(subdir),
        path,
        base: snapshot.to_owned(),
    })
}

/// Find files still holding conflict markers, e.g. after `rebase` left src/a.rs unresolved.
async fn unresolved(path: &Path) -> Result<Vec<String>> {
    let listed = git(path, &["diff", "--name-only", "--diff-filter=U"], &[]).await?;
    let mut files = Vec::new();
    for file in listed.lines() {
        let text = tokio::fs::read_to_string(path.join(file))
            .await
            .unwrap_or_default();
        if text
            .lines()
            .any(|line| line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> "))
        {
            files.push(file.to_owned());
        }
    }
    Ok(files)
}

/// Commit everything the worker changed, e.g. edited src/a.rs -> new HEAD; nothing -> same HEAD.
pub(crate) async fn commit_all(path: &Path, message: &str) -> Result<String> {
    git(path, &["add", "-A"], &[]).await?;
    if !git(path, &["status", "--porcelain"], &[]).await?.is_empty() {
        let mut args = GIT_IDENTITY.to_vec();
        args.extend(["commit", "-q", "--no-verify", "-m", message]);
        git(path, &args, &[]).await?;
    }
    git(path, &["rev-parse", "HEAD"], &[]).await
}

/// Apply a worker's work to the shared checkout if it applies cleanly, else report a conflict.
/// Example: k2 changed src/a.rs from base -> Merged { files: ["src/a.rs"] }.
pub(crate) async fn merge(
    repo: &Path,
    worktree: &NmkWorktree,
    message: &str,
) -> Result<NmkMergeStatus> {
    let markers = unresolved(&worktree.path).await?;
    if !markers.is_empty() {
        // Committing now would ship conflict markers into the shared checkout.
        return Ok(NmkMergeStatus::Conflict {
            detail: format!("unresolved conflict markers in {}", markers.join(", ")),
        });
    }
    let head = commit_all(&worktree.path, message).await?;
    let files = git(
        &worktree.path,
        &["diff", "--name-only", &worktree.base, &head],
        &[],
    )
    .await?;
    if files.is_empty() {
        return Ok(NmkMergeStatus::Empty);
    }
    let patch = scratch_patch(&worktree.path, &worktree.base, &head).await?;
    let patch_arg = patch.to_string_lossy().into_owned();
    let check = git(
        repo,
        &["apply", "--check", "--whitespace=nowarn", &patch_arg],
        &[],
    )
    .await;
    let outcome = match check {
        Ok(_) => {
            git(repo, &["apply", "--whitespace=nowarn", &patch_arg], &[]).await?;
            NmkMergeStatus::Merged {
                files: files.lines().map(str::to_owned).collect(),
            }
        }
        Err(error) => NmkMergeStatus::Conflict {
            detail: error.to_string().chars().take(2000).collect(),
        },
    };
    let _ = tokio::fs::remove_file(&patch).await;
    Ok(outcome)
}

/// Write the binary diff between two commits next to the worktree, e.g. base..head -> k2.patch.
async fn scratch_patch(path: &Path, base: &str, head: &str) -> Result<PathBuf> {
    let output = Command::new("git")
        .args(["diff", "--binary", "--full-index", base, head])
        .current_dir(path)
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        bail!(
            "git diff: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let file = path.with_extension("patch");
    tokio::fs::write(&file, &output.stdout).await?;
    Ok(file)
}

/// Bring the latest shared state into a conflicted worktree so its worker can resolve it.
/// Example: conflict on src/a.rs -> markers in the worktree, base = new snapshot.
pub(crate) async fn rebase(worktree: &NmkWorktree, snapshot: &str) -> Result<NmkWorktree> {
    let mut args = GIT_IDENTITY.to_vec();
    args.extend(["merge", "--no-edit", "-q", snapshot]);
    // A conflicting merge exits non-zero and leaves markers; that is the expected handoff.
    let _ = git(&worktree.path, &args, &[]).await;
    Ok(NmkWorktree {
        base: snapshot.to_owned(),
        ..worktree.clone()
    })
}

/// Delete a worker's worktree and build cache, e.g. after parking k4.
pub(crate) async fn remove(repo: &Path, dir: &Path, worker: &str) -> Result<()> {
    let path = dir.join("worktrees").join(worker);
    if path.exists() {
        let target = path.to_string_lossy().into_owned();
        let _ = git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    let _ = tokio::fs::remove_file(path.with_extension("patch")).await;
    let _ = tokio::fs::remove_dir_all(dir.join("build").join(worker)).await;
    let _ = git(repo, &["worktree", "prune"], &[]).await;
    Ok(())
}

/// Seed a new K's build cache from the shared checkout so its first build is warm.
/// Example: /ws/target/{debug,release} -> <dir>/build/k2/{debug,release} as APFS clones.
/// Only runs when the cache does not exist yet; any failure leaves an empty cache.
pub(crate) async fn seed_build(sources: &[PathBuf], build: &Path) {
    if build.exists() {
        return;
    }
    let seeded = async {
        tokio::fs::create_dir_all(build).await?;
        // macOS only: `cp -c` clones without copying data; elsewhere a cold cache is cheaper.
        if !cfg!(target_os = "macos") {
            return anyhow::Ok(());
        }
        let Some(target) = sources
            .iter()
            .map(|root| root.join("target"))
            .find(|target| target.is_dir())
        else {
            return Ok(());
        };
        // Skip doc/ and the rest: only compiled profiles help the next build.
        for profile in ["debug", "release"] {
            let src = target.join(profile);
            if !src.is_dir() {
                continue;
            }
            // -p keeps mtimes; without it cargo sees every artifact as stale and rebuilds all.
            let output = tokio::process::Command::new("cp")
                .arg("-cRp")
                .arg(&src)
                .arg(build.join(profile))
                .kill_on_drop(true)
                .output()
                .await?;
            anyhow::ensure!(
                output.status.success(),
                "cp {}: {}",
                src.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }
    .await;
    if let Err(error) = seeded {
        log::warn!(
            "NMK build cache seed for {} failed: {error:#}",
            build.display()
        );
        let _ = tokio::fs::remove_dir_all(build).await;
        let _ = tokio::fs::create_dir_all(build).await;
    }
}

/// Per-worker build cache directory, e.g. k2 -> <dir>/build/k2 (used as CARGO_TARGET_DIR).
pub(crate) fn build_dir(dir: &Path, worker: &str) -> PathBuf {
    dir.join("build").join(worker)
}
