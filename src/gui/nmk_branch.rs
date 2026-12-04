//! One branch per change (`nmk/c84`), checked out in its K's worktree. The K commits there
//! with the user's identity (D14); `result` checks the branch before anything uses it; an
//! accepted change's branch is archived as a tag for 7 days once it is in the trunk.
use super::nmk_git::{git, git_exit, git_input, git_input_exit};
use super::nmk_model::NmkWorktree;
use super::nmk_trunk::{self, HEADS, Merged};
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

/// Prefix of every change branch, e.g. "nmk/" + "c84".
pub(crate) const BRANCH_PREFIX: &str = "nmk/";
/// Tag namespace keeping a merged or withdrawn branch's commits, e.g. "nmk/archive/c84".
pub(crate) const ARCHIVE_PREFIX: &str = "refs/tags/nmk/archive/";
/// Subject of the commit gsdv makes of a K's unfinished work before its tree switches.
pub(crate) const WIP_MESSAGE: &str = "wip (gsdv)";
/// How long an archive tag is kept, in seconds (D7: 7 days).
pub(crate) const ARCHIVE_SECS: u64 = 7 * 24 * 60 * 60;

/// Branch of a change for one K: the first K gets `nmk/<change>`, a further K of the same
/// (older, multi-K) change `nmk/<change>-<k>`. Example: ("c84", "k3", false) -> "nmk/c84".
pub(crate) fn branch_name(change: &str, worker: &str, taken: bool) -> String {
    if taken {
        format!("{BRANCH_PREFIX}{change}-{worker}")
    } else {
        format!("{BRANCH_PREFIX}{change}")
    }
}

/// Serializes `worktree add/remove` and branch switches: evicting k2 and re-dispatching it
/// right away must not delete the folder the new tree is being created in.
static TREE_OPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Hold off tree operations while every tree is migrated, e.g. at the first v2 start.
pub(crate) async fn lock_trees() -> tokio::sync::MutexGuard<'static, ()> {
    TREE_OPS.lock().await
}

/// How a K's tree gets onto its change's branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Switch {
    /// Change the tree must hold, e.g. "c84".
    pub change: String,
    /// Its branch, e.g. "nmk/c84".
    pub branch: String,
    /// Plan the tree is brought up to date for, e.g. 2.
    pub plan: u64,
    /// Merge the trunk into the branch afterwards (a new plan, a return, coming back to it).
    pub merge_trunk: bool,
}

/// Commit everything a tree holds as "wip (gsdv)" so a branch switch or a removal keeps it;
/// nothing to commit -> no commit. Example: k3 half done on c79 -> one wip commit on nmk/c79.
pub(crate) async fn wip(path: &Path) -> Result<()> {
    git(path, &["add", "-A"], &[]).await?;
    let (clean, _, _) = git_exit(path, &["diff", "--cached", "--quiet"], &[]).await?;
    if !clean {
        git(
            path,
            &["commit", "-q", "--no-verify", "-m", WIP_MESSAGE],
            &[],
        )
        .await?;
    }
    Ok(())
}

/// Put `worker`'s tree on the branch of its change: create the tree (`worktree add`, the
/// branch from the trunk head when it is new), or switch an existing tree after committing
/// what it held as wip, then merge the trunk when asked (conflict markers are left for the K).
/// Example: k3 on nmk/c79 -> wip commit, `switch nmk/c84`, `merge main` -> markers in a.rs.
/// Returns the tree and the files still holding conflict markers.
pub(crate) async fn switch(
    repo: &Path,
    dir: &Path,
    worker: &str,
    trunk: &str,
    subdir: &Path,
    to: &Switch,
) -> Result<(NmkWorktree, Vec<String>)> {
    let _ops = TREE_OPS.lock().await;
    let path = dir.join("worktrees").join(worker);
    let existed = nmk_trunk::branch_head(repo, &to.branch).await?.is_some();
    if existed {
        for previous in trees_on(repo, &to.branch).await? {
            if previous == path {
                continue;
            }
            if previous.parent() != Some(dir.join("worktrees").as_path()) {
                anyhow::bail!("{} is checked out in an external worktree", to.branch);
            }
            wip(&previous).await?;
            git(&previous, &["switch", "--detach", "-q"], &[]).await?;
        }
    }
    if path.join(".git").exists() {
        let current = nmk_trunk::current_branch(&path).await?;
        if current.as_deref() != Some(to.branch.as_str()) {
            // The work of the change the tree held stays on its branch.
            wip(&path).await?;
            if existed {
                git(&path, &["switch", "-q", &to.branch], &[]).await?;
            } else {
                git(&path, &["switch", "-q", "-c", &to.branch, trunk], &[]).await?;
            }
        }
    } else {
        tokio::fs::create_dir_all(dir.join("worktrees")).await?;
        let target = path.to_string_lossy().into_owned();
        // A stale registration from a deleted folder would block `worktree add`.
        let _ = git(repo, &["worktree", "prune"], &[]).await;
        if existed {
            git(repo, &["worktree", "add", "-q", &target, &to.branch], &[]).await?;
        } else {
            let args = ["worktree", "add", "-q", "-b", &to.branch, &target, trunk];
            git(repo, &args, &[]).await?;
        }
    }
    if to.merge_trunk && existed {
        // A conflicting merge exits non-zero and leaves markers: that is the handoff to the K.
        let _ = git_exit(&path, &["merge", "--no-edit", "-q", trunk], &[]).await?;
    }
    let markers = unresolved(&path).await?;
    let tree = NmkWorktree {
        cwd: path.join(subdir),
        path,
        change: Some(to.change.clone()),
        plan: Some(to.plan),
    };
    Ok((tree, markers))
}

/// Files of a tree still holding conflict markers, e.g. after a trunk merge left src/a.rs.
pub(crate) async fn unresolved(path: &Path) -> Result<Vec<String>> {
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

/// What `result` found on a K's branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Checked {
    /// Deliverable: the branch head and the paths it changes against the trunk (empty when
    /// the K changed nothing), e.g. ("9f1e2a…", ["src/a.rs"]).
    Ready(String, Vec<String>),
    /// Refused; the reason tells the K what to do.
    Refused(String),
    /// It does not merge into the trunk: gsdv merged the trunk into the tree and left
    /// conflict markers in these files.
    Conflict(Vec<String>),
}

/// Check a K's branch for `result` (D14, R6): the tree is on its branch and fully committed,
/// the branch holds no commit of another in-flight branch, and adds no file `.gitignore`
/// ignores; then it must merge into the trunk, else the trunk is merged into the tree.
/// `others` are (change, branch) of every other in-flight branch, e.g. [("c85", "nmk/c85")].
/// Example: k3 left src/a.rs uncommitted -> Refused("commit first: src/a.rs").
pub(crate) async fn check_result(
    tree: &Path,
    branch: &str,
    trunk: &str,
    others: &[(String, String)],
) -> Result<Checked> {
    let current = nmk_trunk::current_branch(tree).await?;
    if current.as_deref() != Some(branch) {
        return Ok(Checked::Refused(format!(
            "your worktree is on {}, not on {branch}; `git switch {branch}` and keep the change's commits there",
            current.as_deref().unwrap_or("a detached HEAD")
        )));
    }
    let dirty = nmk_trunk::status(tree).await?;
    if !dirty.is_empty() {
        return Ok(Checked::Refused(format!(
            "commit your work first (git add, git commit on {branch}); uncommitted: {}",
            sample(&dirty)
        )));
    }
    let head = git(tree, &["rev-parse", "HEAD"], &[]).await?;
    let own_range = format!("{trunk}..{head}");
    let own: Vec<String> = git(tree, &["rev-list", &own_range], &[])
        .await?
        .lines()
        .map(str::to_owned)
        .collect();
    for (change, other) in others {
        let name = format!("{HEADS}{other}");
        let (exists, _, _) = git_exit(tree, &["rev-parse", "--verify", "-q", &name], &[]).await?;
        if !exists {
            continue;
        }
        let range = format!("{trunk}..{name}");
        let theirs = git(tree, &["rev-list", &range], &[]).await?;
        if let Some(shared) = theirs
            .lines()
            .find(|sha| own.iter().any(|mine| mine == sha))
        {
            return Ok(Checked::Refused(format!(
                "{branch} contains commit {} of {change} ({other}); merge only {trunk} into your branch, never another change's branch. Rebuild the branch without it",
                &shared[..shared.len().min(12)]
            )));
        }
    }
    let added_range = format!("{trunk}...{head}");
    let added = git(
        tree,
        &["diff", "--name-only", "-z", "--diff-filter=A", &added_range],
        &[],
    )
    .await?;
    if !added.is_empty() {
        let ignored = check_ignore(tree, added.into_bytes()).await?;
        if !ignored.is_empty() {
            return Ok(Checked::Refused(format!(
                "these files are ignored by .gitignore but were added anyway; evidence and build output stay out of the repository (`git rm --cached` them and commit): {}",
                sample(&ignored)
            )));
        }
    }
    let files: Vec<String> = git(tree, &["diff", "--name-only", &added_range], &[])
        .await?
        .lines()
        .map(str::to_owned)
        .collect();
    if !files.is_empty()
        && let Merged::Conflict(conflicts) = nmk_trunk::merge_tree(tree, trunk, &head).await?
    {
        // Hand the conflict to the K the way a return does: the trunk merged in, markers left.
        let _ = git_exit(tree, &["merge", "--no-edit", "-q", trunk], &[]).await?;
        let mut markers = unresolved(tree).await?;
        if markers.is_empty() {
            markers = conflicts;
        }
        return Ok(Checked::Conflict(markers));
    }
    Ok(Checked::Ready(head, files))
}

/// Paths among NUL-separated `paths` that `.gitignore` ignores (tracked or not), e.g.
/// "acceptance/c86/shot.png\0src/a.rs\0" -> ["acceptance/c86/shot.png"].
async fn check_ignore(dir: &Path, paths: Vec<u8>) -> Result<Vec<String>> {
    let args = ["check-ignore", "--no-index", "-z", "--stdin"];
    let (ok, out, err) = git_input_exit(dir, &args, &[], paths).await?;
    // Exit 1 with nothing on stderr means "none ignored".
    if !ok && !err.is_empty() {
        bail!("git check-ignore: {err}");
    }
    Ok(out
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

/// First few paths for a message, e.g. ["a", "b", "c", "d", "e", "f"] -> "a, b, c, d, e (6 in all)".
pub(crate) fn sample(paths: &[String]) -> String {
    let shown: Vec<&str> = paths.iter().take(5).map(String::as_str).collect();
    if paths.len() > shown.len() {
        format!("{} ({} in all)", shown.join(", "), paths.len())
    } else {
        shown.join(", ")
    }
}

/// Archive a branch whose change reached the trunk or was withdrawn: an annotated tag
/// `nmk/archive/<name>` keeps its commits for [`ARCHIVE_SECS`], the branch is deleted, and a
/// tree still on it is detached first. Example: nmk/c84 -> tag nmk/archive/c84, branch gone.
pub(crate) async fn archive(repo: &Path, branch: &str) -> Result<()> {
    let Some(head) = nmk_trunk::branch_head(repo, branch).await? else {
        return Ok(());
    };
    let name = branch.strip_prefix(BRANCH_PREFIX).unwrap_or(branch);
    let tag = format!("{ARCHIVE_PREFIX}{name}");
    let message = format!("gsdv nmk archive of {branch}");
    // Annotated, so the tag carries the archive time that `prune_archives` reads.
    let short = tag.trim_start_matches("refs/tags/");
    git(
        repo,
        &["tag", "-f", "-a", "-m", &message, short, &head],
        &[],
    )
    .await?;
    for tree in trees_on(repo, branch).await? {
        let _ = git_exit(&tree, &["switch", "--detach", "-q"], &[]).await?;
    }
    git(repo, &["branch", "-D", "-q", branch], &[]).await?;
    Ok(())
}

/// Worktrees that have `branch` checked out, e.g. nmk/c84 -> [~/.gsdv/nmk/…/worktrees/k3].
async fn trees_on(repo: &Path, branch: &str) -> Result<Vec<PathBuf>> {
    let listed = git(repo, &["worktree", "list", "--porcelain"], &[]).await?;
    let wanted = format!("branch {HEADS}{branch}");
    let mut found = Vec::new();
    let mut path = None;
    for line in listed.lines() {
        if let Some(rest) = line.strip_prefix("worktree ") {
            path = Some(PathBuf::from(rest));
        } else if line == wanted
            && let Some(path) = path.take()
        {
            found.push(path);
        }
    }
    Ok(found)
}

/// Delete archive tags older than [`ARCHIVE_SECS`], e.g. nmk/archive/c70 from 8 days ago.
pub(crate) async fn prune_archives(repo: &Path, now_secs: u64) -> Result<Vec<String>> {
    let listed = git(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname) %(creatordate:unix)",
            ARCHIVE_PREFIX.trim_end_matches('/'),
        ],
        &[],
    )
    .await?;
    let mut removed = Vec::new();
    for line in listed.lines() {
        let Some((name, at)) = line.rsplit_once(' ') else {
            continue;
        };
        let at: u64 = at.parse().unwrap_or(u64::MAX);
        if now_secs.saturating_sub(at) > ARCHIVE_SECS {
            git(repo, &["update-ref", "-d", name], &[]).await?;
            removed.push(name.to_owned());
        }
    }
    Ok(removed)
}

/// Build a branch from a patch `base..head` on top of `parent` (a v1 delivery or tree, see
/// `app_nmk_migrate`), dropping added files that `.gitignore` ignores now; `scratch` holds
/// the throwaway index. Returns the commit and the dropped paths, or None when the patch
/// does not apply on `parent`.
/// Example: (trunk, S1, 62a9ac6, "c86 by k1 (migrated)") -> Some((3f2a…, ["acceptance/…"])).
pub(crate) async fn from_patch(
    repo: &Path,
    scratch: &Path,
    parent: &str,
    base: &str,
    head: &str,
    message: &str,
) -> Result<Option<(String, Vec<String>)>> {
    tokio::fs::create_dir_all(scratch).await?;
    let index = scratch.join(format!("migrate-{:016x}.index", rand::random::<u64>()));
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let built: Result<Option<(String, Vec<String>)>> = async {
        git(repo, &["read-tree", parent], &envs).await?;
        let diff = [
            "diff-tree",
            "-r",
            "-p",
            "--binary",
            "--full-index",
            "--no-textconv",
            "--no-ext-diff",
            base,
            head,
        ];
        let patch = super::nmk_git::git_raw(repo, &diff, &[]).await?;
        if !patch.is_empty() {
            let apply = ["apply", "--cached", "--whitespace=nowarn", "-"];
            if git_input(repo, &apply, &envs, patch).await.is_err() {
                return Ok(None);
            }
        }
        let added = git(
            repo,
            &[
                "diff",
                "--cached",
                "--name-only",
                "-z",
                "--diff-filter=A",
                parent,
            ],
            &envs,
        )
        .await?;
        let dropped = if added.is_empty() {
            Vec::new()
        } else {
            check_ignore(repo, added.into_bytes()).await?
        };
        if !dropped.is_empty() {
            let mut input = Vec::new();
            for path in &dropped {
                input.extend_from_slice(path.as_bytes());
                input.push(0);
            }
            let remove = ["update-index", "--force-remove", "-z", "--stdin"];
            git_input(repo, &remove, &envs, input).await?;
        }
        let tree = git(repo, &["write-tree"], &envs).await?;
        let commit = git(
            repo,
            &["commit-tree", &tree, "-p", parent, "-m", message],
            &[],
        )
        .await?;
        Ok(Some((commit, dropped)))
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    built
}

/// Point a branch at a commit, creating it, e.g. ("nmk/c86", "3f2a…").
pub(crate) async fn set_branch(repo: &Path, branch: &str, commit: &str) -> Result<()> {
    if !branch.starts_with(BRANCH_PREFIX) {
        bail!("{branch} is not an NMK branch");
    }
    git(
        repo,
        &["update-ref", &format!("{HEADS}{branch}"), commit],
        &[],
    )
    .await?;
    Ok(())
}
