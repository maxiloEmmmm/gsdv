//! Product patches and containment by content (verification v2): which paths are product code,
//! and whether a deployed build holds a change's product patch. Git ancestry is never asked
//! for a change: a squash or a joint candidate is no descendant of the branch it holds, so a
//! build "contains" a patch exactly when the patch reverse-applies onto the build's source.
use crate::nmk_git;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Directory names whose files are tests, not product, at any depth, e.g. `crates/a/tests/x.rs`.
const TEST_DIRS: [&str; 5] = ["tests", "test", "e2e", "__tests__", "testdata"];
/// Top-level directories that hold no product code: the spec documents and the docs.
const NON_PRODUCT_ROOTS: [&str; 2] = ["gsdv-spec/", "docs/"];

/// Whether a repository path is product code: anything but tests, test data, the spec, the
/// docs and the root Makefile.
/// Example: "src/a.rs" -> true; "tests/e2e/a.sh" -> false; "src/a_test.rs" -> false;
/// "web/app.spec.ts" -> false; "gsdv-spec/ps/p/t.md" -> false; "Makefile" -> false.
pub fn product(path: &str) -> bool {
    if path == "Makefile" || NON_PRODUCT_ROOTS.iter().any(|root| path.starts_with(root)) {
        return false;
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    let file = parts.pop().unwrap_or_default();
    if parts.iter().any(|dir| TEST_DIRS.contains(dir)) {
        return false;
    }
    let stem = file.split('.').next().unwrap_or_default();
    !(stem.ends_with("_test")
        || stem.starts_with("test_")
        || file.contains(".test.")
        || file.contains(".spec."))
}

/// Whether a change that touches `files` touches only tests (or other non-product paths): a
/// development change like that is read by M before it merges.
/// Example: ["tests/e2e/a.sh"] -> true; ["tests/a.rs", "src/a.rs"] -> false; [] -> false.
pub fn test_only(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|path| !product(path))
}

/// A range of commits whose product patch a build must hold, e.g. ("80802bad", "9eba316").
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Range {
    /// Start of the range, e.g. the merge base of the branch and the trunk.
    pub from: String,
    /// End of the range, e.g. the branch head.
    pub to: String,
}

/// What a containment check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Containment {
    /// Every range's product patch is in the build.
    Contained,
    /// Files whose part of a product patch is not in the build, e.g. ["storage/paths.rs"].
    Missing(Vec<String>),
}

/// A scratch index file of one check, removed when dropped.
struct ScratchIndex(PathBuf);

impl Drop for ScratchIndex {
    /// Remove the index file, e.g. `/tmp/gsdv-contains-1f2e.index`.
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The product paths a range changes, e.g. ("80802bad", "9eba316") -> ["src/paths.rs"].
async fn product_files(repo: &Path, range: &Range) -> Result<Vec<String>> {
    Ok(
        crate::nmk_trunk::changed_paths(repo, &range.from, &range.to)
            .await?
            .into_iter()
            .filter(|path| product(path))
            .collect(),
    )
}

/// Whether the build at `deployed` holds the product patch of every range: the ranges are
/// undone one by one, latest first, on a scratch index of `deployed` (a later patch may edit
/// lines an earlier one added, so each is undone on what the later ones left). Ranges without
/// product paths count as held.
/// Example: (repo, "283ba1b2", [80802bad..9eba316 changing storage/paths.rs]) where 283ba1b2
/// still has the old paths.rs -> Missing(["storage/paths.rs"]); a joint candidate holding the
/// same lines -> Contained.
pub async fn contains(repo: &Path, deployed: &str, ranges: &[Range]) -> Result<Containment> {
    let index = ScratchIndex(std::env::temp_dir().join(format!(
        "gsdv-contains-{:016x}.index",
        rand::random::<u64>()
    )));
    let env = [("GIT_INDEX_FILE", index.0.as_path())];
    nmk_git::git(repo, &["read-tree", deployed], &env).await?;
    for range in ranges {
        let files = product_files(repo, range).await?;
        if files.is_empty() {
            continue;
        }
        let mut args = vec![
            "diff",
            "--binary",
            "--full-index",
            "--no-renames",
            &range.from,
            &range.to,
            "--",
        ];
        args.extend(files.iter().map(String::as_str));
        let patch = nmk_git::git_raw(repo, &args, &[]).await?;
        let (ok, _, _) = nmk_git::git_input_exit(
            repo,
            &["apply", "--cached", "--reverse", "--whitespace=nowarn", "-"],
            &env,
            patch,
        )
        .await?;
        if ok {
            continue;
        }
        // Name the files whose part does not undo, each checked on its own.
        let mut missing = Vec::new();
        for file in &files {
            let single = nmk_git::git_raw(
                repo,
                &[
                    "diff",
                    "--binary",
                    "--full-index",
                    "--no-renames",
                    &range.from,
                    &range.to,
                    "--",
                    file,
                ],
                &[],
            )
            .await?;
            let (fits, _, _) = nmk_git::git_input_exit(
                repo,
                &[
                    "apply",
                    "--cached",
                    "--reverse",
                    "--check",
                    "--whitespace=nowarn",
                    "-",
                ],
                &env,
                single,
            )
            .await?;
            if !fits {
                missing.push(file.clone());
            }
        }
        if missing.is_empty() {
            // Only the patch as a whole does not undo; name all of its files.
            missing = files;
        }
        return Ok(Containment::Missing(missing));
    }
    Ok(Containment::Contained)
}

/// What a build must hold for a requirement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Need {
    /// A change's branch: its product patch against the trunk (`merge-base(trunk, head)..head`)
    /// plus the landed patches of its step's prerequisites, latest landed first. With no
    /// product patch at all (a regression step), the trunk version the branch was cut from.
    Change {
        /// Target branch, e.g. "main".
        trunk: String,
        /// Branch head, e.g. "9eba316".
        head: String,
        /// Landed squash ranges of the prerequisite changes, latest first.
        prereqs: Vec<Range>,
    },
    /// Everything a commit holds since it forked from the build, e.g. "4905c24".
    Rev(String),
}

/// Whether the build at `deployed` holds `need` (see [`Need`]).
/// Example: (repo, "283ba1b2", Change {main, 9eba316, []}) with 283ba1b2 the first install ->
/// Missing(["storage/paths.rs", …]); (repo, "a1b2", Rev("80802bad")) with 80802bad an ancestor
/// of a1b2 -> Contained.
pub async fn holds(repo: &Path, deployed: &str, need: &Need) -> Result<Containment> {
    match need {
        Need::Change {
            trunk,
            head,
            prereqs,
        } => {
            let trunk_ref = format!("refs/heads/{trunk}");
            let base = nmk_git::git(repo, &["merge-base", &trunk_ref, head], &[]).await?;
            let mut ranges = vec![Range {
                from: base.clone(),
                to: head.clone(),
            }];
            ranges.extend(prereqs.iter().cloned());
            let mut any = false;
            for range in &ranges {
                any |= !product_files(repo, range).await?.is_empty();
            }
            if any {
                contains(repo, deployed, &ranges).await
            } else {
                Box::pin(holds(repo, deployed, &Need::Rev(base))).await
            }
        }
        Need::Rev(rev) => {
            let (ancestor, _, _) =
                nmk_git::git_exit(repo, &["merge-base", "--is-ancestor", rev, deployed], &[])
                    .await?;
            if ancestor {
                return Ok(Containment::Contained);
            }
            let fork = nmk_git::git(repo, &["merge-base", deployed, rev], &[]).await?;
            contains(
                repo,
                deployed,
                &[Range {
                    from: fork,
                    to: rev.clone(),
                }],
            )
            .await
        }
    }
}
