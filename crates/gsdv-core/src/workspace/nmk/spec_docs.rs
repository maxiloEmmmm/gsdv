//! `spec docs`: the background half that turns the uncommitted files of one level's `docs/` folder
//! in the user's checkout into a commit on top of the spec branch. It reads that folder and
//! nothing else, through an index of its own; `spec_commit` advances the branch.
use super::spec_commit::{Composed, Job};
use crate::nmk_git::{git, git_exit, git_input, git_raw};
use crate::nmk_trunk::{self, Merged};
use crate::workflow_docs::DOCS_DIR;
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::path::Path;

/// The `docs/` folder of the job's repository or project, repository-relative. Example: a project
/// at gsdv-spec/ps/p001.shop/root.md -> "gsdv-spec/ps/p001.shop/docs".
pub(super) fn folder(job: &Job) -> Result<String> {
    let node = job.node.as_ref().context("unknown requirement")?;
    node.repo_document
        .parent()
        .and_then(Path::to_str)
        .map(|dir| format!("{dir}/{DOCS_DIR}"))
        .context("document path is not UTF-8")
}

/// The paths under `dir` that `git status` shows as uncommitted in the checkout, NUL-separated and
/// as raw bytes: new, changed, deleted or staged; ignored files are not among them. Example: a new
/// a.md and a deleted b.md -> b"gsdv-spec/docs/a.md\0gsdv-spec/docs/b.md\0".
async fn uncommitted(repo: &Path, dir: &str) -> Result<Vec<u8>> {
    let args = [
        "--no-optional-locks",
        "--literal-pathspecs",
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--",
        dir,
    ];
    let listed = git_raw(repo, &args, &[]).await?;
    let mut paths = Vec::new();
    // Each entry is two state letters, a space and the path.
    for entry in listed.split(|byte| *byte == 0).filter(|one| one.len() > 3) {
        paths.extend_from_slice(&entry[3..]);
        paths.push(0);
    }
    Ok(paths)
}

/// `<mode> <type> <blob>\t<path>` of each file under `dir` at `commit`; none when either is not
/// there, e.g. a checkout without a commit.
async fn listed(repo: &Path, commit: &str, dir: &str) -> Result<BTreeSet<String>> {
    let (_, out, _) = git_exit(repo, &["ls-tree", "-r", "-z", commit, "--", dir], &[]).await?;
    Ok(out
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The path of a [`listed`] entry, e.g. "100644 blob 3f2a…\ta.md" -> "a.md".
fn path_of(entry: &str) -> &str {
    entry.split_once('\t').map_or(entry, |(_, path)| path)
}

/// What the checkout's uncommitted docs files make of spec branch commit `old`. A checkout on
/// another branch may have started from an older version of a file than the spec branch holds:
/// the two are merged then, and a file both changed differently in one place is refused. Example:
/// a new docs/a.md -> a commit adding it; nothing uncommitted, or all of it on the branch
/// already -> Unchanged.
pub(super) async fn compose(job: &Job, old: &str) -> Result<Composed> {
    let dir = folder(job)?;
    let node = job.node.as_ref().context("unknown requirement")?;
    let id = node.id.rsplit('-').next().unwrap_or(&node.id).to_owned();
    let repo = &job.repo;
    let paths = uncommitted(repo, &dir).await?;
    if paths.is_empty() {
        return Ok(Composed::Unchanged { node: id });
    }
    let index =
        std::env::temp_dir().join(format!("gsdv-docs-{:032x}.index", rand::random::<u128>()));
    let env = [("GIT_INDEX_FILE", index.as_path())];
    let composed = async {
        git(repo, &["read-tree", old], &env).await?;
        let stage = ["update-index", "--add", "--remove", "-z", "--stdin"];
        git_input(repo, &stage, &env, paths).await?;
        let mut tree = git(repo, &["write-tree"], &env).await?;
        let theirs = nmk_trunk::changed_paths(repo, old, &tree).await?;
        // What the checkout started from, against what the spec branch has: files that differ
        // were changed on the branch since.
        let (from, now) = (
            listed(repo, "HEAD", &dir).await?,
            listed(repo, old, &dir).await?,
        );
        let moved: BTreeSet<&str> = from
            .symmetric_difference(&now)
            .map(|entry| path_of(entry))
            .collect();
        if theirs.iter().any(|path| moved.contains(path.as_str())) {
            tree = merge(job, old, &tree, &from, &moved, &env).await?;
        }
        let touched = nmk_trunk::changed_paths(repo, old, &tree).await?;
        if touched.is_empty() {
            return Ok(Composed::Unchanged { node: id });
        }
        let message = format!("spec({id}): {DOCS_DIR}");
        let args = ["commit-tree", &tree, "-p", old, "-m", &message];
        Ok(Composed::Commit {
            commit: git(repo, &args, &[]).await?,
            touched,
            node: id,
        })
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    composed
}

/// Merge the checkout's files (`tree`: `old` with them in) with spec branch commit `old` where both
/// changed the `moved` files since `from`, and return the merged tree. `env` names the private
/// index. Example: the branch added a line on top of docs/a.md, the checkout one at its end ->
/// both; the same line written differently -> Err naming docs/a.md.
async fn merge(
    job: &Job,
    old: &str,
    tree: &str,
    from: &BTreeSet<String>,
    moved: &BTreeSet<&str>,
    env: &[(&str, &Path)],
) -> Result<String> {
    let repo = &job.repo;
    // The common start: `old` with the moved files as the checkout's own commit has them.
    let mut input = Vec::new();
    for path in moved {
        match from.iter().find(|entry| path_of(entry) == *path) {
            Some(entry) => input.extend_from_slice(entry.as_bytes()),
            // Mode 0 removes the path; the object name only has to be as long as one.
            None => {
                let zeros = "0".repeat(tree.len());
                input.extend_from_slice(format!("0 {zeros}\t{path}").as_bytes());
            }
        }
        input.push(0);
    }
    git(repo, &["read-tree", old], env).await?;
    git_input(repo, &["update-index", "-z", "--index-info"], env, input).await?;
    let base = git(repo, &["write-tree"], env).await?;
    let commit = async |tree: &str, parent: Option<&str>| {
        let mut args = vec!["commit-tree", tree, "-m", "gsdv docs merge"];
        args.extend(parent.into_iter().flat_map(|parent| ["-p", parent]));
        git(repo, &args, &[]).await
    };
    let base = commit(&base, None).await?;
    let ours = commit(&format!("{old}^{{tree}}"), Some(&base)).await?;
    let theirs = commit(tree, Some(&base)).await?;
    match nmk_trunk::merge_tree(repo, &ours, &theirs).await? {
        Merged::Clean(merged) | Merged::TrunkSpec(merged, _) => Ok(merged),
        Merged::Conflict(files) => anyhow::bail!(
            "规格分支 {branch} 上这些文件也改过，和你检出里的同一处不一样，gsdv 不覆盖：{}。用 `git show {branch}:<路径>` 看那一版，把它的改动合进你的文件，再 `spec docs`",
            files.join(", "),
            branch = job.branch,
        ),
    }
}
