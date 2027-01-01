//! One branch per change, `nmk/<ns>/<change>`, checked out in the change's worktree. The K
//! commits there with the user's identity; `result` checks the branch before anything uses it; an
//! accepted change's branch is archived as a tag for 7 days once it is in its target branch.
use super::nmk_git::{git, git_exit, git_input_exit};
use super::nmk_trunk::{self, HEADS, Merged};
use crate::workflow_docs::{SpecFile, spec_file};

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

/// Prefix of every change branch, e.g. "nmk/" + "c84".
pub const BRANCH_PREFIX: &str = "nmk/";
/// Tag namespace keeping a merged or withdrawn branch's commits, e.g. "nmk/archive/c84".
pub const ARCHIVE_PREFIX: &str = "refs/tags/nmk/archive/";
/// Subject of the commit gsdv makes of a K's unfinished work before its tree switches.
pub const WIP_MESSAGE: &str = "wip (gsdv)";
/// How long an archive tag is kept, in seconds (D7: 7 days).
pub const ARCHIVE_SECS: u64 = 7 * 24 * 60 * 60;

/// Serializes `worktree add/remove` and branch switches: evicting k2 and re-dispatching it
/// right away must not delete the folder the new tree is being created in.
static TREE_OPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Hold off other tree operations while one runs, e.g. removing a tree before it is re-created.
pub async fn lock_trees() -> tokio::sync::MutexGuard<'static, ()> {
    TREE_OPS.lock().await
}

/// Commit everything a tree holds as "wip (gsdv)" so a branch switch or a removal keeps it;
/// nothing to commit -> no commit. Example: k3 half done on c79 -> one wip commit on nmk/c79.
pub async fn wip(path: &Path) -> Result<()> {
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

/// What a K is told about requirement documents among its conflict markers (design 21, O-69):
/// the branch carries an older copy of them (e.g. cut before the user rewrote the trunk), and
/// the target branch's version is the one. Files of a `docs/` folder are resolved like code. Empty
/// when no marker is in a document.
/// Example: ("main", ["gsdv-spec/ps/p/t.md", "src/a.rs"]) -> " For the documents among them
/// (gsdv-spec/ outside docs/) take main's version (git checkout main -- <file>): they change only
/// through N."; ("main", ["gsdv-spec/docs/a.md"]) -> "".
pub fn spec_conflict_note(trunk: &str, markers: &[String]) -> String {
    if !markers
        .iter()
        .any(|file| spec_file(file) == Some(SpecFile::Document))
    {
        return String::new();
    }
    format!(
        " For the documents among them (gsdv-spec/ outside docs/) take {trunk}'s version (git checkout {trunk} -- <file>): they change only through N."
    )
}

/// Files of a tree still holding conflict markers, e.g. after a trunk merge left src/a.rs.
pub async fn unresolved(path: &Path) -> Result<Vec<String>> {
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
pub enum Checked {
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
/// Whether the K changed requirement documents is judged by content (O-66): the candidate
/// (trunk merged with the branch) must hold the trunk's documents; files of a spec's `docs/`
/// folders are the K's to deliver ([`spec_file`]). A list of the branch's
/// own commits would misjudge a branch cut before the user rewrote the trunk: it still carries
/// the old copies of N's spec commits, whose content the trunk has under new IDs.
/// `others` are (change, branch) of every other in-flight branch, e.g. [("c85", "nmk/c85")].
/// Example: k3 left src/a.rs uncommitted -> Refused("commit first: src/a.rs"); k2's c39 branch
/// cut before `git pull --rebase` rewrote main, no document touched -> Ready.
pub async fn check_result(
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
    // One commit of the trunk for every check: another change may land meanwhile, and its check-off
    // would look like an edit of this branch.
    let at = git(tree, &["rev-parse", &format!("{trunk}^{{commit}}")], &[]).await?;
    let own = own_commits(tree, &at, &head).await?;
    for (change, other) in others {
        let name = format!("{HEADS}{other}");
        let (exists, sha, _) = git_exit(tree, &["rev-parse", "--verify", "-q", &name], &[]).await?;
        if !exists {
            continue;
        }
        // The commit, not the name: the other change may land and its branch go meanwhile.
        let theirs = own_commits(tree, &at, sha.trim()).await?;
        if let Some(shared) = theirs.iter().find(|sha| own.contains(sha)) {
            return Ok(Checked::Refused(format!(
                "{branch} contains commit {} of {change} ({other}); merge only {trunk} into your branch, never another change's branch. Rebuild the branch without it",
                &shared[..shared.len().min(12)]
            )));
        }
    }
    let added_range = format!("{at}...{head}");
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
    let merged = match nmk_trunk::merge_tree(tree, &at, &head).await? {
        // Only old copies of N's documents conflict: the candidate takes the trunk's (O-69).
        Merged::Clean(merged) | Merged::TrunkSpec(merged, _) => merged,
        Merged::Conflict(conflicts) => {
            // Hand the conflict to the K the way a return does: the trunk merged in, markers left.
            let _ = git_exit(tree, &["merge", "--no-edit", "-q", trunk], &[]).await?;
            let mut markers = unresolved(tree).await?;
            if markers.is_empty() {
                markers = conflicts;
            }
            return Ok(Checked::Conflict(markers));
        }
    };
    // What landing the branch would change: the candidate tree against the trunk's.
    let trunk_tree = format!("{at}^{{tree}}");
    let files = nmk_trunk::changed_paths(tree, &trunk_tree, &merged).await?;
    // Documents change only through N's spec commands, on the spec branch (2.5).
    let spec: Vec<String> = files
        .iter()
        .filter(|file| spec_file(file) == Some(SpecFile::Document))
        .cloned()
        .collect();
    if !spec.is_empty() {
        return Ok(Checked::Refused(format!(
            "merged into {trunk}, {branch} would change requirement documents, which only N's spec commands may change: {}. Take {trunk}'s version of them on your branch (git merge {trunk}, then git checkout {trunk} -- <file>, or git rm one {trunk} does not have; commit); files in a docs/ folder of gsdv-spec are yours to deliver. What should change in the documents, `ask` the user",
            sample(&spec)
        )));
    }
    Ok(Checked::Ready(head, files))
}

/// Commits of `head` the trunk has neither as such nor as a patch-equal copy (`--cherry-pick`),
/// merges left out (O-66): a branch cut before the user rebased the trunk (`git pull
/// --rebase`) keeps the old copies of the trunk's commits, shared with every other such
/// branch, and they belong to no change.
/// Example: ("main", nmk/c39 cut before the rebase) -> only k2's own two commits.
async fn own_commits(tree: &Path, trunk: &str, head: &str) -> Result<Vec<String>> {
    let range = format!("{trunk}...{head}");
    let args = [
        "rev-list",
        "--cherry-pick",
        "--right-only",
        "--no-merges",
        range.as_str(),
    ];
    Ok(git(tree, &args, &[])
        .await?
        .lines()
        .map(str::to_owned)
        .collect())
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
pub fn sample(paths: &[String]) -> String {
    let shown: Vec<&str> = paths.iter().take(5).map(String::as_str).collect();
    if paths.len() > shown.len() {
        format!("{} ({} in all)", shown.join(", "), paths.len())
    } else {
        shown.join(", ")
    }
}

/// Archive a branch whose change reached its target branch or was withdrawn: an annotated tag
/// `nmk/archive/<change>` keeps its commits for [`ARCHIVE_SECS`] (an older `nmk/<change>-<k>`
/// keeps its own name), the branch is deleted, and a tree still on it is detached first.
/// Example: (nmk/3.2-upload-retry, c91) -> tag nmk/archive/c91, branch gone.
pub async fn archive(repo: &Path, branch: &str, change: &str) -> Result<()> {
    let Some(head) = nmk_trunk::branch_head(repo, branch).await? else {
        return Ok(());
    };
    let own = format!("{BRANCH_PREFIX}{change}");
    let name = match branch.strip_prefix(BRANCH_PREFIX) {
        Some(rest) if branch.starts_with(&own) => rest,
        _ => change,
    };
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
    nmk_trunk::holders(repo, branch).await
}

/// Delete archive tags older than [`ARCHIVE_SECS`], e.g. nmk/archive/c70 from 8 days ago.
pub async fn prune_archives(repo: &Path, now_secs: u64) -> Result<Vec<String>> {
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
