//! One-time repair of NMK trees checked out before NMK git ignored the user's config (I-29).
//!
//! Under a global `core.autocrlf=true`, `worktree add`, `checkout` and `merge` wrote LF blobs
//! as CRLF into K worktrees and the integration worktree. Commits from that time are clean
//! (autocrlf converted back on `add`), so only working files are wrong. A tracked text file is
//! repaired when its index blob has no CR but the file has CRLF: every CRLF becomes LF. That
//! restores an untouched file exactly and keeps a K's uncommitted edits (written in the CRLF
//! the editor saw). Files with a NUL byte (binary), CRs in the blob, untracked files and
//! conflicted entries are left alone.
use super::nmk_git::{command, git};
use super::nmk_worktree;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// git index mode of a regular file.
const REGULAR: &str = "100644";
/// git index mode of an executable file.
const EXECUTABLE: &str = "100755";
/// Stage of an entry without a conflict.
const MERGED_STAGE: &str = "0";

/// Outcome for one tree, e.g. k2: repaired ["Makefile", "scripts/a.sh"].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repaired {
    /// Tree name, e.g. "k2" or "integration".
    pub tree: String,
    /// Paths rewritten from CRLF to LF, e.g. ["Makefile"].
    pub files: Vec<String>,
    /// Why the tree could not be checked, e.g. "git ls-files: not a git repository".
    pub error: Option<String>,
}

/// Repair every K worktree and the integration worktree under an NMK folder, while no tree is
/// created, switched or removed; `progress(done, total, tree)` reports each tree.
/// Example: <dir>/worktrees/{k1,k2} + integration -> 3 results.
pub(crate) async fn repair(
    dir: &Path,
    progress: super::nmk_integration::Progress<'_>,
) -> Vec<Repaired> {
    let _trees = nmk_worktree::lock_trees().await;
    let mut trees: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(dir.join("worktrees")).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            trees.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            ));
        }
    }
    trees.sort();
    trees.push(("integration".into(), dir.join("integration")));
    let mut results = Vec::new();
    let total = trees.len();
    for (done, (name, path)) in trees.into_iter().enumerate() {
        progress(done, total, &name);
        if !path.join(".git").exists() {
            continue;
        }
        let (files, error) = match repair_tree(&path).await {
            Ok(files) => (files, None),
            Err(error) => (Vec::new(), Some(format!("{error:#}"))),
        };
        results.push(Repaired {
            tree: name,
            files,
            error,
        });
    }
    progress(total, total, "");
    results
}

/// Repair one tree, e.g. a K worktree whose Makefile was checked out as CRLF -> ["Makefile"].
/// A whole checkout can be affected (thousands of files), so blobs come from one
/// `cat-file --batch` and only file names are held, never their contents.
async fn repair_tree(path: &Path) -> Result<Vec<String>> {
    let candidates = crlf_candidates(path).await?;
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = command(path)
        .await
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("run git cat-file")?;
    let mut stdin = child.stdin.take().context("cat-file stdin")?;
    let request: String = candidates
        .iter()
        .map(|(_, blob)| format!("{blob}\n"))
        .collect();
    // Written concurrently: the answers would fill the pipe before all requests are sent.
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(request.as_bytes()).await;
    });
    let mut out = BufReader::new(child.stdout.take().context("cat-file stdout")?);
    let mut files = Vec::new();
    for (name, _) in &candidates {
        // "<blob> blob <size>\n<content>\n"
        let mut header = String::new();
        out.read_line(&mut header).await?;
        let size: usize = header
            .split(' ')
            .nth(2)
            .and_then(|size| size.trim().parse().ok())
            .with_context(|| format!("cat-file answered {header:?}"))?;
        let mut stored = vec![0; size + 1];
        out.read_exact(&mut stored).await?;
        stored.pop();
        if stored.contains(&b'\r') || stored.contains(&0) {
            continue;
        }
        let file = path.join(name);
        let bytes = tokio::fs::read(&file).await?;
        tokio::fs::write(&file, crlf_to_lf(&bytes)).await?;
        files.push(name.clone());
    }
    let _ = writer.await;
    let _ = child.wait().await;
    Ok(files)
}

/// Tracked, conflict-free regular files that hold CRLF and no NUL, with their index blob,
/// e.g. [("Makefile", "3f2a…")].
async fn crlf_candidates(path: &Path) -> Result<Vec<(String, String)>> {
    let listed = git(path, &["ls-files", "-s", "-z"], &[]).await?;
    let mut files = Vec::new();
    for record in listed.split('\0').filter(|record| !record.is_empty()) {
        // "<mode> <blob> <stage>\t<path>", e.g. "100644 3f2a… 0\tMakefile".
        let Some((meta, name)) = record.split_once('\t') else {
            continue;
        };
        let mut fields = meta.split(' ');
        let (Some(mode), Some(blob), Some(MERGED_STAGE)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if mode != REGULAR && mode != EXECUTABLE {
            continue;
        }
        let file = path.join(name);
        // Symlinks and folders (a deleted file replaced by one) are not text files.
        if !tokio::fs::symlink_metadata(&file)
            .await
            .is_ok_and(|meta| meta.is_file())
        {
            continue;
        }
        let Ok(bytes) = tokio::fs::read(&file).await else {
            continue;
        };
        if !has_crlf(&bytes) || bytes.contains(&0) {
            continue;
        }
        files.push((name.to_owned(), blob.to_owned()));
    }
    Ok(files)
}

/// Whether bytes hold a CRLF pair, e.g. b"a\r\nb" -> true.
fn has_crlf(bytes: &[u8]) -> bool {
    bytes.windows(2).any(|pair| pair == b"\r\n")
}

/// Turn every CRLF into LF and keep lone CRs, e.g. b"a\r\nb\rc" -> b"a\nb\rc".
fn crlf_to_lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (i, byte) in bytes.iter().enumerate() {
        if *byte == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            continue;
        }
        out.push(*byte);
    }
    out
}
