//! The integration worktree (latest shared snapshot plus every delivery awaiting a verdict)
//! and landing an accepted change in the shared checkout.
//!
//! Patches are applied to a throwaway index first and the worktree checks out the result
//! once, so a rebuild only rewrites files whose content changes (warm builds stay warm).
use super::nmk_model::{NmkIntegrated, NmkIntegration};
use super::nmk_worktree::{self, SeedReport, git};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// One delivered patch, `git diff base head`, e.g. c4 by k2 on plan 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// Change the patch belongs to.
    pub change_id: String,
    /// Worker that produced it.
    pub worker: String,
    /// Plan the delivery answered.
    pub plan: u64,
    /// Commit the patch is measured from.
    pub base: String,
    /// Commit of the delivered work.
    pub head: String,
}

impl Entry {
    /// Commit subject inside the integration worktree, e.g. "c4 plan 1 by k2".
    fn subject(&self) -> String {
        format!("{} plan {} by {}", self.change_id, self.plan, self.worker)
    }

    /// Ledger record of this entry once applied, e.g. c4/k2/3f2a.
    pub(crate) fn key(&self) -> NmkIntegrated {
        NmkIntegrated {
            change_id: self.change_id.clone(),
            worker: self.worker.clone(),
            head: self.head.clone(),
        }
    }
}

/// An applied patch: change, worker and the paths it touches, e.g. (c4, k2, ["src/a.rs"]).
pub(crate) type Applied = (String, String, Vec<String>);

/// A patch left out of the integration worktree, e.g. c4/k2: "patch failed: src/a.rs:12".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Conflict {
    /// Change of the patch.
    pub change_id: String,
    /// Worker of the patch.
    pub worker: String,
    /// git's explanation, trimmed.
    pub detail: String,
    /// It applies on the shared snapshot alone: only other pending deliveries are in the way,
    /// so it waits for their verdict instead of going back to its K.
    pub alone: bool,
    /// Changes applied before it that touch the same paths, e.g. ["c71"].
    pub behind: Vec<String>,
}

/// What a rebuild produced, e.g. two patches applied and one conflict.
#[derive(Debug, Clone, Default)]
pub(crate) struct Synced {
    /// The integration worktree as it is now.
    pub integration: NmkIntegration,
    /// Applied patches and the paths each touches, e.g. (c4, k2, ["src/a.rs"]).
    pub applied: Vec<Applied>,
    /// Patches left out.
    pub conflicts: Vec<Conflict>,
    /// How the build cache was seeded when the worktree was created.
    pub seed: Option<SeedReport>,
}

/// Where the integration worktree lives, e.g. ~/.gsdv/nmk/<ws>/integration.
pub(crate) fn root(dir: &Path) -> PathBuf {
    dir.join("integration")
}

/// Scratch file next to the NMK folder's other state, e.g. integration-3f2a.index.
fn scratch(dir: &Path, kind: &str) -> PathBuf {
    dir.join(format!("integration-{:016x}.{kind}", rand::random::<u64>()))
}

/// Trim git's error output for the ledger, e.g. the first 2000 characters.
fn detail(error: &anyhow::Error) -> String {
    format!("{error:#}").chars().take(2000).collect()
}

/// Paths a patch touches, e.g. base..head -> ["src/a.rs"].
async fn changed_files(repo: &Path, base: &str, head: &str) -> Result<Vec<String>> {
    let files = git(repo, &["diff", "--name-only", base, head], &[]).await?;
    Ok(files.lines().map(str::to_owned).collect())
}

/// Deliveries the integration worktree was last asked for (older ledgers: the applied ones).
pub(crate) fn tried(integration: &NmkIntegration) -> &[NmkIntegrated] {
    if integration.tried.is_empty() {
        &integration.entries
    } else {
        &integration.tried
    }
}

/// Progress callback of a long git job: (done, total, current item), e.g. (2, 5, "c71/k3").
pub(crate) type Progress<'a> = &'a (dyn Fn(usize, usize, &str) + Send + Sync);

/// Rebuild the integration worktree as `snapshot of the shared checkout + entries`, in order.
/// Nothing is done when the shared checkout and the entries are what `current` already holds.
/// Patches that no longer apply are reported and left out, marked `alone` when they still
/// apply on the snapshot by themselves. `workspace` is the shared folder (maybe a repo
/// subfolder); its `target/` seeds the new worktree's build cache.
/// Example: S + [c4/k2, c6/k3] where c6 conflicts -> head = S + c4, conflicts = [c6/k3].
pub(crate) async fn sync(
    repo: &Path,
    dir: &Path,
    workspace: &Path,
    current: Option<&NmkIntegration>,
    entries: &[Entry],
    progress: Progress<'_>,
) -> Result<Synced> {
    let snapshot = nmk_worktree::snapshot(repo, dir).await?;
    let path = root(dir);
    let subdir = workspace.strip_prefix(repo).unwrap_or(Path::new(""));
    let exists = path.join(".git").exists();
    let keys: Vec<NmkIntegrated> = entries.iter().map(Entry::key).collect();
    if let Some(current) =
        current.filter(|c| exists && c.base == snapshot && tried(c) == keys.as_slice())
    {
        // Shared checkout and deliveries unchanged: the worktree is already right.
        let head = git(&path, &["rev-parse", "HEAD"], &[]).await.ok();
        if head.as_deref() == Some(current.head.as_str()) {
            return Ok(Synced {
                integration: current.clone(),
                ..Synced::default()
            });
        }
    }
    let index = scratch(dir, "index");
    let alone_index = scratch(dir, "alone.index");
    let patch = scratch(dir, "patch");
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let alone_envs = [("GIT_INDEX_FILE", alone_index.as_path())];
    let built: Result<(String, Vec<Applied>, Vec<Conflict>)> = async {
        git(repo, &["read-tree", &snapshot], &envs).await?;
        let mut head = snapshot.clone();
        let mut applied: Vec<Applied> = Vec::new();
        let mut conflicts = Vec::new();
        let mut alone_ready = false;
        for (done, entry) in entries.iter().enumerate() {
            progress(
                done,
                entries.len(),
                &format!("{}/{}", entry.change_id, entry.worker),
            );
            let files = changed_files(repo, &entry.base, &entry.head).await?;
            if files.is_empty() {
                applied.push((entry.change_id.clone(), entry.worker.clone(), files));
                continue;
            }
            nmk_worktree::write_patch(repo, &entry.base, &entry.head, &patch).await?;
            let patch_arg = patch.to_string_lossy().into_owned();
            let check = git(
                repo,
                &[
                    "apply",
                    "--cached",
                    "--check",
                    "--whitespace=nowarn",
                    &patch_arg,
                ],
                &envs,
            )
            .await;
            if let Err(error) = check {
                // Does it apply on the snapshot by itself? Then only other deliveries are in
                // the way. The index is read once and never written.
                if !alone_ready {
                    git(repo, &["read-tree", &snapshot], &alone_envs).await?;
                    alone_ready = true;
                }
                let alone_check = [
                    "apply",
                    "--cached",
                    "--check",
                    "--whitespace=nowarn",
                    &patch_arg,
                ];
                let alone = git(repo, &alone_check, &alone_envs).await.is_ok();
                let mut behind: Vec<String> = applied
                    .iter()
                    .filter(|(_, _, touched)| touched.iter().any(|file| files.contains(file)))
                    .map(|(change, _, _)| change.clone())
                    .collect();
                behind.sort();
                behind.dedup();
                conflicts.push(Conflict {
                    change_id: entry.change_id.clone(),
                    worker: entry.worker.clone(),
                    detail: detail(&error),
                    alone,
                    behind,
                });
                continue;
            }
            git(
                repo,
                &["apply", "--cached", "--whitespace=nowarn", &patch_arg],
                &envs,
            )
            .await?;
            let tree = git(repo, &["write-tree"], &envs).await?;
            let subject = entry.subject();
            let args = ["commit-tree", &tree, "-p", &head, "-m", &subject];
            head = git(repo, &args, &[]).await?;
            applied.push((entry.change_id.clone(), entry.worker.clone(), files));
        }
        Ok((head, applied, conflicts))
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    let _ = tokio::fs::remove_file(&alone_index).await;
    let _ = tokio::fs::remove_file(&patch).await;
    progress(entries.len(), entries.len(), "");
    let (head, applied, conflicts) = built?;
    if exists {
        // A user-started merge would block checkout; the worktree belongs to gsdv.
        let _ = git(&path, &["merge", "--abort"], &[]).await;
        // Only files whose content differs are rewritten; untracked files stay.
        git(&path, &["checkout", "--detach", "-f", &head], &[]).await?;
    } else {
        tokio::fs::create_dir_all(dir).await?;
        let target = path.to_string_lossy().into_owned();
        // A stale registration from a deleted folder would block `worktree add`.
        let _ = git(repo, &["worktree", "prune"], &[]).await;
        git(repo, &["worktree", "add", "--detach", &target, &head], &[]).await?;
    }
    // Joining "" would add a trailing slash to the path shown to the user.
    let cwd = if subdir.as_os_str().is_empty() {
        path.clone()
    } else {
        path.join(subdir)
    };
    let seed = if exists {
        None
    } else {
        // Same cargo-only warm-up as a K's cache, into the target/ cargo uses here by default.
        let (source, build) = if workspace.join("target").is_dir() {
            (workspace.to_owned(), cwd.join("target"))
        } else {
            (repo.to_owned(), path.join("target"))
        };
        Some(nmk_worktree::seed_build(&[source], &build).await)
    };
    Ok(Synced {
        integration: NmkIntegration {
            path,
            cwd,
            base: snapshot,
            head,
            entries: applied
                .iter()
                .filter_map(|(change, worker, _)| {
                    entries
                        .iter()
                        .find(|e| &e.change_id == change && &e.worker == worker)
                        .map(Entry::key)
                })
                .collect(),
            tried: keys,
        },
        applied,
        conflicts,
        seed,
    })
}

/// Result of writing an accepted change into the shared checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Landed {
    /// Written (or already there); paths per worker, e.g. k2 -> ["src/a.rs"].
    Done(Vec<(String, Vec<String>)>),
    /// The shared checkout changed in the same place, e.g. "patch failed: src/a.rs:3".
    Conflict(String),
}

/// Write an accepted change's patches into the shared checkout's working tree (no commit,
/// index untouched, uncommitted user edits kept). All patches are combined on a scratch index
/// first, so the change lands whole or not at all; patches already present are skipped,
/// which makes a repeated landing (after a restart) a no-op. The change's work refs go.
/// The working tree is written by a two-tree `read-tree -m -u` on the snapshot's own index:
/// only paths the change touches are written, byte for byte, and a path the user changed
/// since the snapshot is refused instead of overwritten. (`git apply` on the working tree
/// is not used: git 2.50 crashes in it when attributes come from GIT_ATTR_SOURCE.)
/// Example: c4 by k2 and k3 -> one write of both; the user edited src/a.rs -> Conflict.
pub(crate) async fn land(
    repo: &Path,
    dir: &Path,
    change: &str,
    entries: &[Entry],
) -> Result<Landed> {
    let (snapshot, shared_index) = nmk_worktree::snapshot_indexed(repo, dir).await?;
    let index = scratch(dir, "index");
    let patch = scratch(dir, "patch");
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let outcome: Result<Landed> = async {
        git(repo, &["read-tree", &snapshot], &envs).await?;
        let mut files = Vec::new();
        let patch_arg = patch.to_string_lossy().into_owned();
        for entry in entries {
            let touched = changed_files(repo, &entry.base, &entry.head).await?;
            if touched.is_empty() {
                files.push((entry.worker.clone(), touched));
                continue;
            }
            nmk_worktree::write_patch(repo, &entry.base, &entry.head, &patch).await?;
            let reverse = [
                "apply",
                "--cached",
                "-R",
                "--check",
                "--whitespace=nowarn",
                &patch_arg,
            ];
            if git(repo, &reverse, &envs).await.is_err() {
                let check = [
                    "apply",
                    "--cached",
                    "--check",
                    "--whitespace=nowarn",
                    &patch_arg,
                ];
                if let Err(error) = git(repo, &check, &envs).await {
                    return Ok(Landed::Conflict(detail(&error)));
                }
                git(
                    repo,
                    &["apply", "--cached", "--whitespace=nowarn", &patch_arg],
                    &envs,
                )
                .await?;
            }
            files.push((entry.worker.clone(), touched));
        }
        let tree = git(repo, &["write-tree"], &envs).await?;
        let spec = format!("{snapshot}^{{tree}}");
        if git(repo, &["rev-parse", &spec], &[]).await? != tree {
            let shared = [("GIT_INDEX_FILE", shared_index.as_path())];
            let write = ["read-tree", "-m", "-u", &snapshot, &tree];
            if let Err(error) = git(repo, &write, &shared).await {
                if !refused(&error) {
                    return Err(error);
                }
                // The user edited a touched file (or created a new one) since the snapshot.
                return Ok(Landed::Conflict(detail(&error)));
            }
        }
        Ok(Landed::Done(files))
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    let _ = tokio::fs::remove_file(&patch).await;
    let _ = tokio::fs::remove_file(&shared_index).await;
    if matches!(outcome, Ok(Landed::Done(_))) {
        nmk_worktree::drop_work(repo, change).await;
    }
    outcome
}

/// Whether `read-tree -u` refused to overwrite the user's files (a conflict) rather than
/// failed (a full disk). Example: "Entry 'a.rs' not uptodate. Cannot merge." -> true.
fn refused(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}");
    ["not uptodate", "would be overwritten", "would be lost"]
        .iter()
        .any(|phrase| text.contains(phrase))
}
