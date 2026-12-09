//! The trunk: the branch the shared checkout was on when NMK started (D3). Accepted changes
//! reach it as one squash commit each (D1), and `advance` is the only way gsdv moves it.
//!
//! Everything here is plumbing (`merge-tree`, `commit-tree`, two-tree `read-tree`,
//! `update-ref` with the old value), so the user's hooks and merge settings play no part and
//! the user's own index keeps what they staged.
use super::nmk_git::{command, git, git_exit};
use anyhow::{Result, bail};
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Prefix of a local branch ref, e.g. "refs/heads/" + "main".
pub const HEADS: &str = "refs/heads/";

/// Outcome of merging two commits without a working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merged {
    /// The merged tree, e.g. "4b825dc6…".
    Clean(String),
    /// Paths that conflict, e.g. ["src/a.rs"].
    Conflict(Vec<String>),
}

/// Merge `theirs` into `ours` in memory (`git merge-tree --write-tree`), e.g. trunk + nmk/c84.
/// Example: both edited src/a.rs differently -> Conflict(["src/a.rs"]).
pub async fn merge_tree(repo: &Path, ours: &str, theirs: &str) -> Result<Merged> {
    let args = [
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        ours,
        theirs,
    ];
    let (ok, out, err) = git_exit(repo, &args, &[]).await?;
    let mut lines = out.lines();
    let tree = lines.next().unwrap_or_default().trim().to_owned();
    if ok && !tree.is_empty() {
        return Ok(Merged::Clean(tree));
    }
    // Exit 1 with a tree line means conflicts; anything else is a real failure.
    let files: Vec<String> = lines
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    if tree.is_empty() || files.is_empty() {
        bail!("git merge-tree {ours} {theirs}: {err}");
    }
    let mut files = files;
    files.sort();
    files.dedup();
    Ok(Merged::Conflict(files))
}

/// Branch the checkout is on, e.g. Some("main"); None for a detached HEAD.
pub async fn current_branch(repo: &Path) -> Result<Option<String>> {
    let (ok, out, _) = git_exit(repo, &["symbolic-ref", "-q", "--short", "HEAD"], &[]).await?;
    Ok(ok.then(|| out.trim().to_owned()).filter(|b| !b.is_empty()))
}

/// Commit a branch points at, e.g. ("main") -> "1b42a4e…"; None when it does not exist.
pub async fn branch_head(repo: &Path, branch: &str) -> Result<Option<String>> {
    let name = format!("{HEADS}{branch}");
    let (ok, out, _) = git_exit(repo, &["rev-parse", "--verify", "-q", &name], &[]).await?;
    Ok(ok.then(|| out.trim().to_owned()))
}

/// What squashing a change onto the trunk came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Squashed {
    /// One commit on top of the trunk head holding the whole change, and the paths it
    /// changes, e.g. ("7c0d9e1…", ["src/a.rs"]).
    Commit(String, Vec<String>),
    /// The change no longer merges into the trunk, e.g. ["src/a.rs"].
    Conflict(Vec<String>),
}

/// Squash the given branch heads (one per K of the change, usually one) onto `trunk`
/// as one single-parent commit, without touching any working tree (D1).
/// Example: (trunk 1b42a4e, [nmk/c84 head], "c84 marjie: Batch download") -> Commit(7c0d9e1).
pub async fn squash_commit(
    repo: &Path,
    trunk: &str,
    heads: &[String],
    message: &str,
) -> Result<Squashed> {
    // Merge the heads one by one; intermediate merge commits only give the next merge its
    // base and are never referenced.
    let mut tip = trunk.to_owned();
    let mut tree = git(repo, &["rev-parse", &format!("{trunk}^{{tree}}")], &[]).await?;
    for head in heads {
        match merge_tree(repo, &tip, head).await? {
            Merged::Conflict(files) => return Ok(Squashed::Conflict(files)),
            Merged::Clean(merged) => {
                tree = merged;
                let args = [
                    "commit-tree",
                    tree.as_str(),
                    "-p",
                    tip.as_str(),
                    "-p",
                    head.as_str(),
                    "-m",
                    "gsdv nmk squash step",
                ];
                tip = git(repo, &args, &[]).await?;
            }
        }
    }
    let commit = git(
        repo,
        &["commit-tree", &tree, "-p", trunk, "-m", message],
        &[],
    )
    .await?;
    let files = git(
        repo,
        &[
            "diff-tree",
            "--no-commit-id",
            "--name-only",
            "-r",
            trunk,
            &commit,
        ],
        &[],
    )
    .await?
    .lines()
    .map(str::to_owned)
    .collect();
    Ok(Squashed::Commit(commit, files))
}

/// What advancing the trunk came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advanced {
    /// The trunk and the shared checkout are at the new commit.
    Done,
    /// Uncommitted changes in the shared checkout touch these paths; nothing was written.
    Overlap(Vec<String>),
    /// The trunk is no longer at the expected commit (the user committed); nothing written.
    Moved(String),
    /// The shared checkout is on another branch now, e.g. Some("feature"); nothing written.
    Switched(Option<String>),
}

/// Move `branch` from `old` to `new` in the shared checkout `repo`, the way `git merge
/// --ff-only` would update its files: a two-tree `read-tree -m -u old new` on the checkout's
/// own index (only paths that differ are written; the user's other edits and staged changes
/// stay; an edited path in the way is refused), while a prepared ref transaction holds the
/// branch lock.
/// Example: (main, 1b42a4e, 7c0d9e1), user edited an unrelated file -> Done, edit kept.
pub async fn advance(repo: &Path, branch: &str, old: &str, new: &str) -> Result<Advanced> {
    let current = current_branch(repo).await?;
    if current.as_deref() != Some(branch) {
        return Ok(Advanced::Switched(current));
    }
    match branch_head(repo, branch).await? {
        Some(head) if head == old => {}
        Some(head) => return Ok(Advanced::Moved(head)),
        None => bail!("trunk branch {branch} is gone"),
    }
    // Stale stat data would make unchanged files look edited; exit 1 just means "dirty".
    let _ = git_exit(repo, &["update-index", "-q", "--refresh"], &[]).await?;
    let name = format!("{HEADS}{branch}");
    let mut transaction = command(repo)
        .await
        .args(["update-ref", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = transaction.stdin.take().expect("piped git stdin");
    let mut output = BufReader::new(transaction.stdout.take().expect("piped git stdout"));
    input
        .write_all(format!("start\nupdate {name} {new} {old}\nprepare\n").as_bytes())
        .await?;
    let mut started = String::new();
    output.read_line(&mut started).await?;
    let mut prepared = String::new();
    output.read_line(&mut prepared).await?;
    if prepared.trim() != "prepare: ok" {
        drop(input);
        let error = transaction.wait_with_output().await?;
        if let Some(head) = branch_head(repo, branch).await?
            && head != old
        {
            return Ok(Advanced::Moved(head));
        }
        bail!(
            "git could not lock {branch}: {}",
            String::from_utf8_lossy(&error.stderr).trim()
        );
    }
    // Check again under the branch lock before touching the checkout.
    let current = current_branch(repo).await?;
    if current.as_deref() != Some(branch) {
        drop(input);
        transaction.wait().await?;
        return Ok(Advanced::Switched(current));
    }
    let (ok, _, err) = git_exit(repo, &["read-tree", "-m", "-u", old, new], &[]).await?;
    if !ok {
        drop(input);
        transaction.wait().await?;
        let paths = refused_paths(&err);
        if paths.is_empty() {
            bail!("git read-tree -m -u {old} {new}: {err}");
        }
        return Ok(Advanced::Overlap(paths));
    }
    let _ = input.write_all(b"commit\n").await;
    drop(input);
    let committed = transaction.wait_with_output().await?;
    if !committed.status.success() && branch_head(repo, branch).await?.as_deref() != Some(new) {
        let (restored, _, rollback) =
            git_exit(repo, &["read-tree", "-m", "-u", new, old], &[]).await?;
        if !restored {
            bail!("NMK checkout rollback failed after updating {branch}: {rollback}");
        }
        bail!(
            "git could not advance {branch}: {}",
            String::from_utf8_lossy(&committed.stderr).trim()
        );
    }
    Ok(Advanced::Done)
}

/// Paths `read-tree -u` refused to overwrite, from its message, e.g.
/// "error: Entry 'a.rs' not uptodate. Cannot merge." -> ["a.rs"]; empty for other failures.
fn refused_paths(err: &str) -> Vec<String> {
    let refused = ["not uptodate", "would be overwritten", "would be lost"]
        .iter()
        .any(|phrase| err.contains(phrase));
    if !refused {
        return Vec::new();
    }
    let mut paths = Vec::new();
    for line in err.lines() {
        if let Some(rest) = line.split_once("Entry '").map(|(_, rest)| rest)
            && let Some((path, _)) = rest.split_once('\'')
        {
            paths.push(path.to_owned());
        } else if let Some(rest) = line.split_once("working tree file '").map(|(_, rest)| rest)
            && let Some((path, _)) = rest.split_once('\'')
        {
            paths.push(path.to_owned());
        } else if let Some(path) = line.strip_prefix('\t') {
            // The list form: "...would be overwritten by merge:\n\ta.rs\n\tb.rs".
            paths.push(path.trim().to_owned());
        }
    }
    if paths.is_empty() {
        // Refused, but in a wording without names: still an overlap, not a failure.
        paths.push("(unnamed)".into());
    }
    paths.sort();
    paths.dedup();
    paths
}

/// Uncommitted paths of a checkout as `git status` lists them (untracked included, ignored
/// not), without taking the index lock, e.g. ["src/a.rs", "acceptance/"].
pub async fn status(repo: &Path) -> Result<Vec<String>> {
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=normal",
    ];
    let out = super::nmk_git::git_raw(repo, &args, &[]).await?;
    let mut paths = Vec::new();
    let mut fields = out.split(|byte| *byte == 0).peekable();
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        paths.push(String::from_utf8_lossy(&entry[3..]).into_owned());
        // A rename or copy carries its source path as the next field.
        if matches!(entry[0], b'R' | b'C') {
            fields.next();
        }
    }
    Ok(paths)
}

/// Paths that differ between two trees or commits, e.g. ("4be1", "9c03") -> ["gsdv-spec/t.md"].
pub async fn changed_paths(repo: &Path, a: &str, b: &str) -> Result<Vec<String>> {
    let out = super::nmk_git::git_raw(
        repo,
        &["diff-tree", "-r", "-z", "--no-renames", "--name-only", a, b],
        &[],
    )
    .await?;
    Ok(out
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

/// Create a single-path commit from `old`, e.g. update a requirement document without
/// reading or changing the shared index.
pub async fn commit_document(
    repo: &Path,
    old: &str,
    document: &Path,
    text: Vec<u8>,
    message: &str,
) -> Result<String> {
    use super::nmk_git::git_input;
    let path = document
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("non-UTF-8 document path"))?;
    let blob = git_input(repo, &["hash-object", "-w", "--stdin"], &[], text).await?;
    let git_dir = git(repo, &["rev-parse", "--absolute-git-dir"], &[]).await?;
    let index =
        Path::new(&git_dir).join(format!("gsdv-spec-{:032x}.index", rand::random::<u128>()));
    let env = [("GIT_INDEX_FILE", index.as_path())];
    let result = async {
        git(repo, &["read-tree", old], &env).await?;
        git(
            repo,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{blob},{path}"),
            ],
            &env,
        )
        .await?;
        let tree = git(repo, &["write-tree"], &env).await?;
        git(repo, &["commit-tree", &tree, "-p", old, "-m", message], &[]).await
    }
    .await;
    let _ = tokio::fs::remove_file(index).await;
    result
}
