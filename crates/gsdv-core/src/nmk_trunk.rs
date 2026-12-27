//! Moving NMK's branches: each lane's target branch gets accepted changes as one squash commit
//! each (D1), each repository's spec branch gets document commits, and `advance` is the only
//! way gsdv moves either, together with every worktree that has the branch checked out
//! (design 2.4).
//!
//! Everything here is plumbing (`merge-tree`, `commit-tree`, two-tree `read-tree`,
//! `update-ref` with the old value), so the user's hooks and merge settings play no part and
//! the user's own index keeps what they staged.
use super::nmk_docs_index::{self, Adopted};
use super::nmk_git::{command, git, git_exit, git_input, git_raw};
use crate::workflow_docs::{SpecFile, spec_file};
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Prefix of a local branch ref, e.g. "refs/heads/" + "main".
pub const HEADS: &str = "refs/heads/";

/// Outcome of merging two commits without a working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merged {
    /// The merged tree, e.g. "4b825dc6…".
    Clean(String),
    /// Merged once the conflicts, all in requirement documents, took `ours`' documents
    /// (O-69): the tree and those documents, e.g. ("4b82…", ["gsdv-spec/ps/p/t.md"]).
    TrunkSpec(String, Vec<String>),
    /// Paths that conflict, e.g. ["src/a.rs"].
    Conflict(Vec<String>),
}

impl Merged {
    /// The merged tree when the merge went through, e.g. Clean("4b82…") -> Some("4b82…");
    /// Conflict([..]) -> None.
    pub fn tree(&self) -> Option<&str> {
        match self {
            Self::Clean(tree) | Self::TrunkSpec(tree, _) => Some(tree),
            Self::Conflict(_) => None,
        }
    }
}

/// Merge `theirs` into `ours` in memory (`git merge-tree --write-tree`), e.g. trunk + nmk/c84.
/// `ours` is always the trunk side (the target branch, plus deliveries merged before it) and
/// `theirs` a K's branch. A K never owns requirement documents (2.5), so when every conflict is
/// in one the merge takes `ours`' documents and goes through (O-69: a branch cut
/// before the user rewrote the trunk carries old copies of N's spec commits, which later spec
/// writes conflict with). Any other conflict is reported as it is, one in a file of a `docs/`
/// folder too: a K delivers those.
/// Example: both edited src/a.rs differently -> Conflict(["src/a.rs"]); only the task document
/// conflicts -> TrunkSpec(tree holding ours' documents, ["gsdv-spec/ps/p/t.md"]).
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
    if files
        .iter()
        .all(|file| spec_file(file) == Some(SpecFile::Document))
    {
        let merged = with_documents_of(repo, &tree, ours).await?;
        return Ok(Merged::TrunkSpec(merged, files));
    }
    Ok(Merged::Conflict(files))
}

/// `tree` with every requirement document as commit `ours` has it (gone when `ours` has none);
/// code and files of `docs/` folders stay as `tree` has them.
/// Example: (merge-tree output with conflict markers in gsdv-spec/ps/p/t.md, main) -> a tree
/// whose documents are main's and whose src/ and gsdv-spec/docs/ are the merge's.
async fn with_documents_of(repo: &Path, tree: &str, ours: &str) -> Result<String> {
    let spec = crate::workflow::GSDV_SPEC_DIR;
    let listed = git_raw(repo, &["ls-tree", "-r", "-z", ours, "--", spec], &[]).await?;
    let own: std::collections::HashMap<&[u8], &[u8]> = listed
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            // Each entry is `<mode> <type> <object>\t<path>`, which `--index-info` reads too.
            let tab = entry.iter().position(|byte| *byte == b'\t')?;
            Some((&entry[tab + 1..], entry))
        })
        .collect();
    let mut input = Vec::new();
    for path in changed_paths(repo, &format!("{ours}^{{tree}}"), tree).await? {
        if spec_file(&path) != Some(SpecFile::Document) {
            continue;
        }
        match own.get(path.as_bytes()) {
            Some(entry) => input.extend_from_slice(entry),
            // Mode 0 removes the path; the object name only has to be as long as one.
            None => {
                input.extend_from_slice(format!("0 {}\t{path}", "0".repeat(tree.len())).as_bytes())
            }
        }
        input.push(0);
    }
    let index =
        std::env::temp_dir().join(format!("gsdv-merge-{:032x}.index", rand::random::<u128>()));
    let env = [("GIT_INDEX_FILE", index.as_path())];
    let written = async {
        git(repo, &["read-tree", tree], &env).await?;
        git_input(repo, &["update-index", "-z", "--index-info"], &env, input).await?;
        git(repo, &["write-tree"], &env).await
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    written
}

/// Branch the checkout is on, e.g. Some("main"); None for a detached HEAD.
pub async fn current_branch(repo: &Path) -> Result<Option<String>> {
    let (ok, out, _) = git_exit(repo, &["symbolic-ref", "-q", "--short", "HEAD"], &[]).await?;
    Ok(ok.then(|| out.trim().to_owned()).filter(|b| !b.is_empty()))
}

/// Whether `old`, a head gsdv saw earlier, is no longer in the history of `new` (the branch was
/// rewritten: `git pull --rebase`, reset, amend; O-66). A commit gc removed counts as gone; a
/// git failure that says nothing is not reported as a rewrite.
/// Example: (orbit-api, 2fec66c, 5415228 after `pull --rebase`) -> true; (a, a's child) -> false.
pub async fn left_branch(repo: &Path, old: &str, new: &str) -> bool {
    let args = ["merge-base", "--is-ancestor", old, new];
    match git_exit(repo, &args, &[]).await {
        Ok((true, _, _)) => false,
        // Exit 1, nothing printed: not an ancestor.
        Ok((false, _, err)) if err.trim().is_empty() => true,
        // Exit 128: the old commit may be gone (gc); then it is not on the branch either.
        Ok((false, _, _)) => {
            let object = format!("{old}^{{commit}}");
            matches!(
                git_exit(repo, &["cat-file", "-e", &object], &[]).await,
                Ok((false, _, _))
            )
        }
        Err(error) => {
            log::warn!("git merge-base --is-ancestor {old} {new}: {error:#}");
            false
        }
    }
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

/// Squash a change's branch head onto `trunk` as one single-parent commit, without touching any
/// working tree (D1).
/// Example: (trunk 1b42a4e, nmk/main/c84 head, "c84 marjie: Batch download") -> Commit(7c0d9e1).
pub async fn squash_commit(
    repo: &Path,
    trunk: &str,
    head: &str,
    message: &str,
) -> Result<Squashed> {
    let tree = match merge_tree(repo, trunk, head).await? {
        Merged::Conflict(files) => return Ok(Squashed::Conflict(files)),
        Merged::Clean(tree) | Merged::TrunkSpec(tree, _) => tree,
    };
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

/// What advancing a branch came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advanced {
    /// The branch (and every checkout of it) is at the new commit.
    Done,
    /// Uncommitted changes in a checkout of the branch touch some paths; nothing was written.
    Overlap {
        /// The checkout in the way, as git lists it, e.g. /w/.worktrees/svc-1.15.
        checkout: PathBuf,
        /// The refused paths, e.g. ["src/a.rs"].
        paths: Vec<String>,
    },
    /// The branch is no longer at the expected commit (the user committed); nothing written.
    Moved(String),
}

/// Worktrees of `repo` that have `branch` checked out, e.g. main -> [/w/svc/a]. Paths are as
/// git lists them (resolved).
pub async fn holders(repo: &Path, branch: &str) -> Result<Vec<PathBuf>> {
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

/// Move `branch` of `repo` from `old` to `new` (design 2.4). The ref moves by a CAS ref
/// transaction (`update-ref` with the old value); every worktree that has the branch checked
/// out (the repository directory or any other worktree of the repository) is updated in place
/// the way `git merge --ff-only` would, a two-tree `read-tree -m -u old new` on that worktree's
/// own index: only paths that differ are written, the user's other edits and staged changes
/// stay, and an edited path in the way is refused (`Overlap` naming that worktree, nothing
/// written anywhere), except a file of a `docs/` folder that is as `new` has it already
/// ([`nmk_docs_index`]). The holders are looked up again under the branch lock of the prepared
/// transaction. gsdv's own K, trial and run worktrees never hold a target or spec branch (a K
/// branch is a new `nmk/…` branch, trial and run trees are detached).
/// Example: (svc/a on feature, main, 1b42a4e, 7c0d9e1) -> Done, only refs/heads/main moved;
/// main checked out in /w/.worktrees/a-main -> Done, its files show 7c0d9e1.
pub async fn advance(repo: &Path, branch: &str, old: &str, new: &str) -> Result<Advanced> {
    let first = holders(repo, branch).await?;
    match branch_head(repo, branch).await? {
        Some(head) if head == old => {}
        Some(head) => return Ok(Advanced::Moved(head)),
        None => bail!("branch {branch} is gone"),
    }
    for checkout in &first {
        // Stale stat data would make unchanged files look edited; exit 1 just means "dirty".
        let _ = git_exit(checkout, &["update-index", "-q", "--refresh"], &[]).await?;
    }
    let name = format!("{HEADS}{branch}");
    // Not killed when gsdv drops it (quit mid-advance): a killed git leaves `<branch>.lock`
    // behind and every later write of the branch fails; closing its stdin aborts the
    // transaction and git removes the lock itself.
    let mut transaction = command(repo)
        .await
        .kill_on_drop(false)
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
    // Check again under the branch lock before touching any checkout.
    if holders(repo, branch).await? != first {
        drop(input);
        transaction.wait().await?;
        // Checked out or released between the two looks: the next try takes the new set.
        return Ok(Advanced::Moved(old.to_owned()));
    }
    let mut updated: Vec<(&Path, Adopted)> = Vec::new();
    for checkout in &first {
        let mut adopted = Adopted::default();
        let tried = match nmk_docs_index::adopt(checkout, old, new).await {
            Ok(own) => {
                adopted = own;
                git_exit(checkout, &["read-tree", "-m", "-u", old, new], &[]).await
            }
            Err(error) => Err(error),
        };
        let refused = match tried {
            Ok((true, _, _)) => {
                updated.push((checkout, adopted));
                continue;
            }
            Ok((false, _, err)) => Ok(err),
            Err(error) => Err(error),
        };
        // Abort the ref and put back the checkouts already moved: nothing is written.
        drop(input);
        transaction.wait().await?;
        nmk_docs_index::put_back(checkout, adopted).await?;
        restore(updated, branch, new, old).await?;
        let err = refused?;
        let paths = refused_paths(&err);
        if paths.is_empty() {
            bail!(
                "git read-tree -m -u {old} {new} in {}: {err}",
                checkout.display()
            );
        }
        return Ok(Advanced::Overlap {
            checkout: checkout.clone(),
            paths,
        });
    }
    let _ = input.write_all(b"commit\n").await;
    drop(input);
    let committed = transaction.wait_with_output().await?;
    if !committed.status.success() && branch_head(repo, branch).await?.as_deref() != Some(new) {
        restore(updated, branch, new, old).await?;
        bail!(
            "git could not advance {branch}: {}",
            String::from_utf8_lossy(&committed.stderr).trim()
        );
    }
    Ok(Advanced::Done)
}

/// Put checkouts that `advance` already moved from `new` back to `old` when the advance does
/// not go through, e.g. ([/w/a], main, 7c0d9e1, 1b42a4e) -> /w/a's files at 1b42a4e again; docs
/// files it had uncommitted before are so again and keep their content.
async fn restore(
    checkouts: Vec<(&Path, Adopted)>,
    branch: &str,
    new: &str,
    old: &str,
) -> Result<()> {
    for (checkout, adopted) in checkouts {
        // First: `read-tree` leaves an entry that is at `old` already, and its file, alone.
        nmk_docs_index::put_back(checkout, adopted).await?;
        let (restored, _, rollback) =
            git_exit(checkout, &["read-tree", "-m", "-u", new, old], &[]).await?;
        if !restored {
            bail!(
                "NMK checkout rollback in {} failed after updating {branch}: {rollback}",
                checkout.display()
            );
        }
    }
    Ok(())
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
