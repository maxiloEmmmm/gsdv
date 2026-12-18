//! A lane's trial worktree (the integration worktree of v1): the head of the lane's target
//! branch plus every branch of that lane awaiting a verdict, merged in order with
//! `merge-tree`, for the user to try. One per lane (G8=a), removed while nothing of the lane
//! awaits a verdict (G9=a).
//!
//! The merges happen in memory and the worktree checks out the result once, so a rebuild only
//! rewrites files whose content changes (warm builds stay warm). Gates never run here: one
//! pending change failing would count against the others (D4).
use super::nmk_git::git;
use super::nmk_model::{NmkIntegrated, NmkIntegration};
use super::nmk_trunk::{self, Merged};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// One delivered branch, e.g. nmk/c4 by k2 on plan 1 at 3f2a.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Change the branch belongs to.
    pub change_id: String,
    /// Worker that delivered it.
    pub worker: String,
    /// Plan the delivery answered.
    pub plan: u64,
    /// Delivered branch head.
    pub head: String,
}

impl Entry {
    /// Subject of its merge commit in the trial worktree, e.g. "c4 plan 1 by k2".
    fn subject(&self) -> String {
        format!("{} plan {} by {}", self.change_id, self.plan, self.worker)
    }

    /// Ledger record of this entry once merged, e.g. c4/k2/3f2a.
    pub fn key(&self) -> NmkIntegrated {
        NmkIntegrated {
            change_id: self.change_id.clone(),
            worker: self.worker.clone(),
            head: self.head.clone(),
        }
    }
}

/// A merged branch: change, worker and the paths it changes, e.g. (c4, k2, ["src/a.rs"]).
pub type Applied = (String, String, Vec<String>);

/// A branch left out of the trial worktree, e.g. c4/k2: "conflicts in src/a.rs".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// Change of the branch.
    pub change_id: String,
    /// Worker of the branch.
    pub worker: String,
    /// What conflicts, e.g. "conflicts in src/a.rs".
    pub detail: String,
    /// It merges into the trunk alone: only other pending deliveries are in the way, so it
    /// waits for their verdict instead of going back to its K.
    pub alone: bool,
    /// Changes merged before it that touch the same paths, e.g. ["c71"].
    pub behind: Vec<String>,
}

/// What a rebuild produced, e.g. two branches merged and one conflict.
#[derive(Debug, Clone, Default)]
pub struct Synced {
    /// The trial worktree as it is now; None after it was removed (nothing awaits a verdict).
    pub integration: Option<NmkIntegration>,
    /// Merged branches and the paths each changes, e.g. (c4, k2, ["src/a.rs"]).
    pub applied: Vec<Applied>,
    /// Branches left out.
    pub conflicts: Vec<Conflict>,
    /// Branches merged with the target branch's version of their conflicting requirement
    /// documents (O-69), as "change/worker", e.g. ["c40/k2"].
    pub spec_taken: Vec<String>,
}

/// Where a lane's trial worktree lives (design 2.5): `<dir>/trial/<repo-key>/<branch-key>`,
/// the branch key being the branch with `/` as `-` plus a short hash (no two branches meet).
/// Example: (dir, "a-1f2e3d4c", "release/3.2") -> <dir>/trial/a-1f2e3d4c/release-3.2-5b1c.
pub fn root(dir: &Path, repo_key: &str, branch: &str) -> PathBuf {
    let hash = xxhash_rust::xxh3::xxh3_64(branch.as_bytes());
    let key = format!("{}-{:04x}", branch.replace('/', "-"), hash >> 48);
    dir.join("trial").join(repo_key).join(key)
}

/// Remove a trial worktree, e.g. when its lane has no delivery awaiting a verdict (G9=a).
async fn remove(repo: &Path, path: &Path) -> Result<()> {
    if path.exists() {
        let target = path.to_string_lossy().into_owned();
        let _ = git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        tokio::fs::remove_dir_all(path).await.ok();
    }
    let _ = git(repo, &["worktree", "prune"], &[]).await;
    Ok(())
}

/// Paths a branch changes against the trunk (`trunk...head`), e.g. ["src/a.rs"].
pub async fn changed_files(repo: &Path, trunk: &str, head: &str) -> Result<Vec<String>> {
    let range = format!("{trunk}...{head}");
    let files = git(repo, &["diff", "--name-only", &range], &[]).await?;
    Ok(files.lines().map(str::to_owned).collect())
}

/// Deliveries the trial worktree was last asked for (older ledgers: the applied ones).
pub fn tried(integration: &NmkIntegration) -> &[NmkIntegrated] {
    if integration.tried.is_empty() {
        &integration.entries
    } else {
        &integration.tried
    }
}

/// Progress callback of a long git job: (done, total, current item), e.g. (2, 5, "c71/k3").
pub type Progress<'a> = &'a (dyn Fn(usize, usize, &str) + Send + Sync);

/// Rebuild the trial worktree at `path` as `trunk + entries` (trunk = the lane's branch
/// head), merged in order; with no entries it is removed (G9=a). Nothing is done when the head
/// and the entries are what `current` already holds. Branches that do not merge are reported
/// and left out, marked `alone` when they still merge into the branch by themselves.
/// Example: main + [nmk/c4, nmk/c6] where c6 conflicts -> head = main + c4, conflicts = [c6/k3].
pub async fn sync(
    repo: &Path,
    path: &Path,
    trunk: &str,
    current: Option<&NmkIntegration>,
    entries: &[Entry],
    progress: Progress<'_>,
) -> Result<Synced> {
    if entries.is_empty() {
        remove(repo, current.map_or(path, |trial| trial.path.as_path())).await?;
        return Ok(Synced::default());
    }
    let path = path.to_path_buf();
    let exists = path.join(".git").exists();
    let keys: Vec<NmkIntegrated> = entries.iter().map(Entry::key).collect();
    if let Some(current) =
        current.filter(|c| exists && c.base == trunk && tried(c) == keys.as_slice())
    {
        // Trunk and deliveries unchanged: the worktree is already right.
        let head = git(&path, &["rev-parse", "HEAD"], &[]).await.ok();
        if head.as_deref() == Some(current.head.as_str()) {
            return Ok(Synced {
                integration: Some(current.clone()),
                ..Synced::default()
            });
        }
    }
    let mut head = trunk.to_owned();
    let mut applied: Vec<Applied> = Vec::new();
    let mut conflicts = Vec::new();
    let mut spec_taken = Vec::new();
    for (done, entry) in entries.iter().enumerate() {
        progress(
            done,
            entries.len(),
            &format!("{}/{}", entry.change_id, entry.worker),
        );
        let files = changed_files(repo, trunk, &entry.head).await?;
        if files.is_empty() {
            applied.push((entry.change_id.clone(), entry.worker.clone(), files));
            continue;
        }
        let merged = nmk_trunk::merge_tree(repo, &head, &entry.head).await?;
        if matches!(merged, Merged::TrunkSpec(..)) {
            // Only old copies of N's documents were in the way; the trunk's version is in.
            spec_taken.push(format!("{}/{}", entry.change_id, entry.worker));
        }
        match merged {
            Merged::Clean(tree) | Merged::TrunkSpec(tree, _) => {
                let subject = entry.subject();
                let args = [
                    "commit-tree",
                    tree.as_str(),
                    "-p",
                    head.as_str(),
                    "-p",
                    entry.head.as_str(),
                    "-m",
                    subject.as_str(),
                ];
                head = git(repo, &args, &[]).await?;
                applied.push((entry.change_id.clone(), entry.worker.clone(), files));
            }
            Merged::Conflict(paths) => {
                // Does it merge into the trunk by itself? Then only other deliveries are in
                // the way.
                let alone = nmk_trunk::merge_tree(repo, trunk, &entry.head)
                    .await?
                    .tree()
                    .is_some();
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
                    detail: format!("conflicts in {}", paths.join(", ")),
                    alone,
                    behind,
                });
            }
        }
    }
    progress(entries.len(), entries.len(), "");
    if exists {
        // A user-started merge would block checkout; the worktree belongs to gsdv.
        let _ = git(&path, &["merge", "--abort"], &[]).await;
        // Only files whose content differs are rewritten; untracked files stay.
        git(&path, &["checkout", "--detach", "-f", &head], &[]).await?;
    } else {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let target = path.to_string_lossy().into_owned();
        // A stale registration from a deleted folder would block `worktree add`.
        let _ = git(repo, &["worktree", "prune"], &[]).await;
        git(repo, &["worktree", "add", "--detach", &target, &head], &[]).await?;
        // The user builds and tries it here: it starts from the shared checkout's build state.
        crate::nmk_seed::seed(repo, &path).await;
    }
    let cwd = path.clone();
    Ok(Synced {
        integration: Some(NmkIntegration {
            path,
            cwd,
            base: trunk.to_owned(),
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
        }),
        applied,
        conflicts,
        spec_taken,
    })
}
