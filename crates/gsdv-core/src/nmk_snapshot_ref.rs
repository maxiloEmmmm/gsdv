//! Keep-alive refs of plan spec snapshots (O-66): a plan's snapshot names spec commits by ID
//! (`git show <commit>:<document>`), and the user may rewrite the branch they were on (`git pull
//! --rebase`). gsdv's own ref `refs/nmk/snap/<change>/<plan>/<repo-key>` keeps each such commit
//! reachable, independent of reflog and tags, until the change lands. Written only when a
//! snapshot is recorded, deleted only when its change lands.
use crate::nmk_git::git;
use anyhow::Result;
use std::path::Path;

/// Namespace of the snapshot refs, e.g. "refs/nmk/snap/" + "c39/0/orbit-api-1a2b3c4d".
pub const SNAP_PREFIX: &str = "refs/nmk/snap/";

/// The ref keeping one repository's commit of a plan's snapshot.
/// Example: ("c39", 0, "orbit-api-1a2b3c4d") -> "refs/nmk/snap/c39/0/orbit-api-1a2b3c4d".
pub fn name(change: &str, plan: u64, repo_key: &str) -> String {
    format!("{SNAP_PREFIX}{change}/{plan}/{repo_key}")
}

/// Point the snapshot ref of (change, plan) in `repo` at `commit`, creating it.
/// Example: (orbit-api, "c39", 0, "orbit-api-1a2b3c4d", "2fec66c…") -> the commit stays
/// reachable after main is rebased.
pub async fn keep(
    repo: &Path,
    change: &str,
    plan: u64,
    repo_key: &str,
    commit: &str,
) -> Result<()> {
    let name = name(change, plan, repo_key);
    git(repo, &["update-ref", &name, commit], &[]).await?;
    Ok(())
}

/// Delete every snapshot ref of `change` in `repo`; returns how many went.
/// Example: (orbit-api, "c39") after c39 landed -> 2 (plans 0 and 1).
pub async fn drop_change(repo: &Path, change: &str) -> Result<usize> {
    let scope = format!("{SNAP_PREFIX}{change}/");
    let listed = git(repo, &["for-each-ref", "--format=%(refname)", &scope], &[]).await?;
    let mut removed = 0;
    for name in listed.lines().filter(|name| !name.is_empty()) {
        git(repo, &["update-ref", "-d", name], &[]).await?;
        removed += 1;
    }
    Ok(removed)
}
