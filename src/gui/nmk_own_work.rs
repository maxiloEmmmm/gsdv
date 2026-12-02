//! A change's patch holds only what its own K did for it (I-36).
//!
//! gsdv merges nothing but shared snapshots into a K's tree, and the patch is measured from
//! the snapshot merged last, so everything in `base..head` is the K's work. Trees from before
//! that rule may still hold an integration head that was merged in on a conflict: commits
//! gsdv built for other deliveries ("c71 plan 2 by k3"), whose content would ship, and land,
//! under this change's name. [`check`] finds such commits behind a merge and rebuilds the
//! work on the newest snapshot it contains, without their content: a path holding exactly
//! one of their versions goes back to the snapshot; a path the K changed on top of theirs is
//! kept and reported, since only the K can tell the parts apart. The state before the
//! rebuild stays reachable under a backup ref.
use super::nmk_git::{git, git_input, git_raw};
use super::nmk_worktree::{self, SNAPSHOT_REF};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Prefix of the refs that keep a K's work as it was before a rebuild.
const BACKUP_PREFIX: &str = "refs/gsdv-nmk/backup";

/// The parts of a delivery commit's subject gsdv writes in the integration worktree, e.g.
/// "c71 plan 2 by k3" -> Some(("c71", "k3")); "gsdv nmk snapshot" -> None.
pub(crate) fn delivery_subject(subject: &str) -> Option<(&str, &str)> {
    let (change, rest) = subject.split_once(" plan ")?;
    let (plan, worker) = rest.split_once(" by ")?;
    let single = |part: &str| !part.is_empty() && !part.contains(' ');
    (plan.parse::<u64>().is_ok() && single(change) && single(worker)).then_some((change, worker))
}

/// Whether an object ID is git's null ID, e.g. the new side of a deleted path.
fn is_null(oid: &str) -> bool {
    oid.bytes().all(|byte| byte == b'0')
}

/// Work rebuilt without other changes' content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stripped {
    /// Snapshot the clean work sits on; the patch base from now on.
    pub base: String,
    /// Commit of the clean work, a child of `base`.
    pub head: String,
    /// Other deliveries found in the history, e.g. ["c71 plan 2 by k3"].
    pub foreign: Vec<String>,
    /// Paths that held only their content and went back to the snapshot.
    pub dropped: Vec<String>,
    /// Paths the K changed on top of their content; kept as they are, for the K to sort out.
    pub contested: Vec<String>,
    /// Ref keeping the work as it was, e.g. refs/gsdv-nmk/backup/c70/k8/8b3b7dd33833.
    pub backup: String,
}

/// Changed paths between two commits with their new mode and blob (null blob = deleted),
/// e.g. (S, W) -> {"a.txt": ("100644", "3f2a…")}.
async fn changes(repo: &Path, from: &str, to: &str) -> Result<BTreeMap<String, (String, String)>> {
    let args = [
        "diff-tree",
        "-r",
        "-z",
        "--no-renames",
        "--no-commit-id",
        from,
        to,
    ];
    let raw = git_raw(repo, &args, &[]).await?;
    let mut found = BTreeMap::new();
    let mut fields = raw.split(|byte| *byte == 0);
    // "-z" records: ":<old mode> <new mode> <old blob> <new blob> <status>" NUL "<path>" NUL.
    while let (Some(meta), Some(path)) = (fields.next(), fields.next()) {
        let meta = String::from_utf8_lossy(meta);
        let parts: Vec<&str> = meta.trim_start_matches(':').split(' ').collect();
        if parts.len() < 4 {
            continue;
        }
        found.insert(
            String::from_utf8_lossy(path).into_owned(),
            (parts[1].to_owned(), parts[3].to_owned()),
        );
    }
    Ok(found)
}

/// Other deliveries' commits that `work` merged in, as (commit, parent, subject); empty when
/// its history holds only snapshots and this K's own commits. They sit behind the second
/// parent of a merge (gsdv merges only snapshots and, before I-36, integration heads).
/// Example: k8's c70 work after a conflict merge -> [("49f0f3d…", "b68886b…", "c71 plan 2 by k3")].
async fn foreign_commits(
    repo: &Path,
    work: &str,
    base: &str,
    change: &str,
    worker: &str,
) -> Result<Vec<(String, String, String)>> {
    let not_base = format!("^{base}");
    let merges = git(
        repo,
        &["rev-list", "--merges", "--parents", work, &not_base],
        &[],
    )
    .await?;
    let merged: Vec<&str> = merges
        .lines()
        .flat_map(|line| line.split(' ').skip(2))
        .collect();
    if merged.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["log", "--format=%H%x09%P%x09%s"];
    args.extend(merged.iter().copied());
    args.push(&not_base);
    let log = git(repo, &args, &[]).await?;
    Ok(log
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            let (commit, parents, subject) = (fields.next()?, fields.next()?, fields.next()?);
            let (of, by) = delivery_subject(subject)?;
            ((of, by) != (change, worker)).then(|| {
                let parent = parents.split(' ').next().unwrap_or_default();
                (commit.to_owned(), parent.to_owned(), subject.to_owned())
            })
        })
        .collect())
}

/// Whether `work` holds other deliveries' commits, without rebuilding anything.
/// Example: a tree that merged an integration head on a conflict -> true.
pub(crate) async fn tainted(repo: &Path, change: &str, worker: &str, work: &str) -> Result<bool> {
    let Some(base) = newest_snapshot(repo, work).await else {
        return Ok(false);
    };
    Ok(!foreign_commits(repo, work, &base, change, worker)
        .await?
        .is_empty())
}

/// Newest shared snapshot `work` contains (snapshots form one chain), e.g. the one merged last.
async fn newest_snapshot(repo: &Path, work: &str) -> Option<String> {
    let tip = git(repo, &["rev-parse", "--verify", "-q", SNAPSHOT_REF], &[])
        .await
        .ok()?;
    git(repo, &["merge-base", work, &tip], &[]).await.ok()
}

/// Check one change's work and rebuild it when other deliveries' content is in it; None when
/// it is clean. `work` is a commit of the K's work (see [`tree_state`] for a tree);
/// `scratch` holds the throwaway index. Example: c70 by k8 with c71's files merged in ->
/// Some(Stripped { dropped: [c71's files], contested: [], .. }).
pub(crate) async fn check(
    repo: &Path,
    scratch: &Path,
    change: &str,
    worker: &str,
    work: &str,
) -> Result<Option<Stripped>> {
    let Some(base) = newest_snapshot(repo, work).await else {
        return Ok(None);
    };
    let foreign = foreign_commits(repo, work, &base, change, worker).await?;
    if foreign.is_empty() {
        return Ok(None);
    }
    // Every version their commits gave a path, e.g. "acceptance/c71/a.md" -> {blob of plan 2}.
    let mut theirs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (commit, parent, _) in &foreign {
        for (path, (_, blob)) in changes(repo, parent, commit).await? {
            theirs.entry(path).or_default().insert(blob);
        }
    }
    let mut info = Vec::new();
    let (mut dropped, mut contested) = (Vec::new(), Vec::new());
    for (path, (mode, blob)) in changes(repo, &base, work).await? {
        match theirs.get(&path) {
            Some(versions) if versions.contains(&blob) => {
                dropped.push(path);
                continue;
            }
            Some(_) => contested.push(path.clone()),
            None => {}
        }
        // `--index-info` record; mode 0 removes the path.
        let mode = if is_null(&blob) { "0" } else { mode.as_str() };
        info.extend_from_slice(format!("{mode} {blob}\t{path}").as_bytes());
        info.push(0);
    }
    tokio::fs::create_dir_all(scratch).await?;
    let index = scratch.join(format!("own-work-{:016x}.index", rand::random::<u64>()));
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let built: Result<String> = async {
        git(repo, &["read-tree", &base], &envs).await?;
        git_input(repo, &["update-index", "-z", "--index-info"], &envs, info).await?;
        let tree = git(repo, &["write-tree"], &envs).await?;
        let message = format!("{change} own work by {worker}");
        git(
            repo,
            &["commit-tree", &tree, "-p", &base, "-m", &message],
            &[],
        )
        .await
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    let head = built?;
    let short: String = work.chars().take(12).collect();
    let backup = format!("{BACKUP_PREFIX}/{change}/{worker}/{short}");
    git(repo, &["update-ref", &backup, work], &[]).await?;
    Ok(Some(Stripped {
        base,
        head,
        foreign: foreign.into_iter().map(|(_, _, subject)| subject).collect(),
        dropped,
        contested,
        backup,
    }))
}

/// Commit of everything a tree holds: HEAD plus uncommitted and untracked (not ignored)
/// files, with an unfinished merge's other side as second parent. Example: clean tree -> HEAD.
pub(crate) async fn tree_state(tree: &Path, scratch: &Path) -> Result<String> {
    let head = git(tree, &["rev-parse", "HEAD"], &[]).await?;
    let merging = git(tree, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], &[])
        .await
        .ok();
    tokio::fs::create_dir_all(scratch).await?;
    let index = scratch.join(format!("own-tree-{:016x}.index", rand::random::<u64>()));
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let built: Result<String> = async {
        // Start from the tree's own index: its stat data spares re-hashing unchanged files.
        let own = git(tree, &["rev-parse", "--git-path", "index"], &[]).await?;
        if tokio::fs::copy(tree.join(&own), &index).await.is_err() {
            git(tree, &["read-tree", "HEAD"], &envs).await?;
        }
        git(tree, &["add", "-A"], &envs).await?;
        let written = git(tree, &["write-tree"], &envs).await?;
        let current = git(tree, &["rev-parse", "HEAD^{tree}"], &[]).await?;
        if merging.is_none() && written == current {
            return Ok(head.clone());
        }
        let mut args = vec!["commit-tree", written.as_str(), "-p", head.as_str()];
        if let Some(other) = merging.as_deref() {
            args.extend(["-p", other]);
        }
        args.extend(["-m", "worktree state before the own-work check"]);
        git(tree, &args, &[]).await
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    built
}

/// Put a tree on rebuilt work: an unfinished merge is dropped, files of other changes go.
/// Ignored files (dependencies, build output) stay. Example: k8 -> checked out at `head`.
pub(crate) async fn install(tree: &Path, head: &str) -> Result<()> {
    let _ = git(tree, &["merge", "--abort"], &[]).await;
    git(tree, &["checkout", "--detach", "-f", head], &[]).await?;
    git(tree, &["clean", "-fd"], &[]).await?;
    Ok(())
}

/// One change of one K to check at startup: its tree (when the tree holds this change) and
/// its delivery, e.g. c70/k8 with worktrees/k8 and delivery base..head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// Change, e.g. "c70".
    pub change: String,
    /// Worker, e.g. "k8".
    pub worker: String,
    /// The K's worktree when it holds this change.
    pub tree: Option<PathBuf>,
    /// The latest delivery as (base, head), e.g. ("45fe836…", "e8326d4…").
    pub delivery: Option<(String, String)>,
}

/// What the startup check changed for one change of one K.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fixed {
    /// Change, e.g. "c70".
    pub change: String,
    /// Worker, e.g. "k8".
    pub worker: String,
    /// The tree (or, without a tree, the work ref) was rebuilt: its new base and the details.
    pub work: Option<Stripped>,
    /// The delivery was rebuilt; true when its patch is unchanged (only the bases moved).
    pub delivery: Option<(Stripped, bool)>,
}

/// Check every candidate plus the work refs of `open` changes without a tree, rebuild what
/// holds other deliveries' content, and report per change. Trees are put on the rebuilt
/// work and the work refs follow. `progress(done, total, item)` reports each step.
/// Example: k8's tree with c71 merged in -> [Fixed { change: "c70", worker: "k8", .. }].
pub(crate) async fn scan(
    repo: &Path,
    scratch: &Path,
    mut candidates: Vec<Candidate>,
    open: &BTreeSet<String>,
    progress: &(dyn Fn(usize, usize, &str) + Send + Sync),
) -> Vec<Result<Fixed, String>> {
    if let Ok(refs) = git(
        repo,
        &["for-each-ref", "--format=%(refname)", "refs/gsdv-nmk/work/"],
        &[],
    )
    .await
    {
        for name in refs.lines() {
            let mut parts = name.trim_start_matches("refs/gsdv-nmk/work/").split('/');
            let (Some(change), Some(worker)) = (parts.next(), parts.next()) else {
                continue;
            };
            let known = candidates
                .iter()
                .any(|c| c.change == change && c.worker == worker);
            if open.contains(change) && !known {
                candidates.push(Candidate {
                    change: change.to_owned(),
                    worker: worker.to_owned(),
                    tree: None,
                    delivery: None,
                });
            }
        }
    }
    let total = candidates.len();
    let mut results = Vec::new();
    for (done, candidate) in candidates.into_iter().enumerate() {
        progress(
            done,
            total,
            &format!("{} {}", candidate.worker, candidate.change),
        );
        match check_candidate(repo, scratch, &candidate).await {
            Ok(Some(fixed)) => results.push(Ok(fixed)),
            Ok(None) => {}
            Err(error) => results.push(Err(format!(
                "{} {}: {error:#}",
                candidate.worker, candidate.change
            ))),
        }
    }
    progress(total, total, "");
    results
}

/// Check one candidate: its tree (or work ref) and its delivery. See [`scan`].
async fn check_candidate(
    repo: &Path,
    scratch: &Path,
    candidate: &Candidate,
) -> Result<Option<Fixed>> {
    let (change, worker) = (candidate.change.as_str(), candidate.worker.as_str());
    let tree = candidate
        .tree
        .as_deref()
        .filter(|tree| tree.join(".git").exists());
    let mut work = None;
    // Commit the tree or ref held before and what it became, to reuse for the delivery.
    let mut rebuilt: Option<(String, Stripped)> = None;
    if let Some(tree) = tree {
        let head = git(tree, &["rev-parse", "HEAD"], &[]).await?;
        let merging = git(tree, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], &[])
            .await
            .is_ok();
        // Uncommitted edits never add foreign history; only a merge (done or unfinished) does.
        if merging || tainted(repo, change, worker, &head).await? {
            let state = tree_state(tree, scratch).await?;
            if let Some(stripped) = check(repo, scratch, change, worker, &state).await? {
                install(tree, &stripped.head).await?;
                rebuilt = Some((state, stripped.clone()));
                work = Some(stripped);
            }
        }
    } else if let Some(head) = nmk_worktree::work_head(repo, change, worker).await
        && let Some(stripped) = check(repo, scratch, change, worker, &head).await?
    {
        rebuilt = Some((head, stripped.clone()));
        work = Some(stripped);
    }
    if let Some(stripped) = &work {
        let name = nmk_worktree::work_ref(change, worker);
        git(repo, &["update-ref", &name, &stripped.head], &[]).await?;
    }
    let mut delivery = None;
    if let Some((base, head)) = &candidate.delivery {
        let stripped = match &rebuilt {
            Some((from, stripped)) if from == head => Some(stripped.clone()),
            _ => check(repo, scratch, change, worker, head).await?,
        };
        if let Some(stripped) = stripped {
            let same = changes(repo, base, head).await?
                == changes(repo, &stripped.base, &stripped.head).await?;
            delivery = Some((stripped, same));
        }
    }
    if work.is_none() && delivery.is_none() {
        return Ok(None);
    }
    Ok(Some(Fixed {
        change: change.to_owned(),
        worker: worker.to_owned(),
        work,
        delivery,
    }))
}
