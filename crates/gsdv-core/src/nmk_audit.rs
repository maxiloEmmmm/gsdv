//! Audit requirement edits using the same N's provider transcript and the N's repository's spec
//! checkout (NMK multi-repo G1=a): a file the N changed there directly, not through a spec
//! command, is a finding. Without a spec checkout the repository directory is audited.

use super::{agent::AgentKind, nmk_git, nmk_trunk, session_stream, spec_source};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Bound reads of provider transcripts and requirement files.
const AUDIT_BYTES: u64 = 2 * 1024 * 1024;

/// What one N's turn is audited against.
#[derive(Debug, Clone)]
pub enum AuditTree {
    /// The repository directory (no spec checkout): paths relative to the repository root.
    Repo(PathBuf),
    /// The repository's spec checkout: paths relative to its `gsdv-spec/` work tree.
    Checkout {
        /// Absolute repository path, e.g. /w/svc/a.
        repo: PathBuf,
        /// The repository's spec checkout.
        checkout: spec_source::Checkout,
    },
}

impl AuditTree {
    /// Prefix that tool paths are made relative to, e.g. the checkout's `gsdv-spec/`.
    fn root(&self) -> &Path {
        match self {
            Self::Repo(repo) => repo,
            Self::Checkout { checkout, .. } => &checkout.work,
        }
    }

    /// Directory every audited write must be below, e.g. /w/svc/a/gsdv-spec.
    fn spec(&self) -> PathBuf {
        match self {
            Self::Repo(repo) => repo.join(crate::workflow::GSDV_SPEC_DIR),
            Self::Checkout { checkout, .. } => checkout.work.clone(),
        }
    }

    /// Uncommitted paths now, e.g. ["ps/x/root.md"] in a checkout.
    async fn dirty(&self) -> Result<Vec<String>> {
        match self {
            Self::Repo(repo) => nmk_trunk::status(repo).await,
            Self::Checkout { repo, checkout } => spec_source::dirty(repo, checkout).await,
        }
    }

    /// The commit the tree's files are compared with, e.g. the checkout's recorded commit.
    async fn head(&self) -> Result<String> {
        match self {
            Self::Repo(repo) => nmk_git::git(repo, &["rev-parse", "HEAD"], &[]).await,
            Self::Checkout { checkout, .. } => checkout
                .current()
                .await
                .ok_or_else(|| anyhow::anyhow!("spec checkout is not built")),
        }
    }
}

/// The audited tree before an N turn, e.g. notes already modified by the user.
pub struct Baseline {
    /// Repository directory or spec checkout of the N's repository.
    tree: AuditTree,
    /// Paths already dirty before the provider wrote.
    dirty: BTreeSet<String>,
}

/// Audit findings after one N turn.
#[derive(Debug, Default)]
pub struct Findings {
    /// Requirement files restored after reproducing the N's writes exactly.
    pub restored: Vec<String>,
    /// Newly dirty paths whose bytes cannot be attributed exclusively to this N.
    pub observed: Vec<String>,
}

/// Capture the dirty state before work, without entering the app event loop. The spec
/// checkout is audited when it is built, else the repository directory.
/// Example: (/w/svc/a, Some(checkout)) with a built checkout -> its dirty paths.
pub async fn baseline(repo: &Path, checkout: Option<spec_source::Checkout>) -> Result<Baseline> {
    let tree = match checkout {
        Some(checkout) if checkout.current().await.is_some() => AuditTree::Checkout {
            repo: repo.to_path_buf(),
            checkout,
        },
        _ => AuditTree::Repo(repo.to_path_buf()),
    };
    let dirty = tree.dirty().await?.into_iter().collect();
    Ok(Baseline { tree, dirty })
}

/// Review only new changes made during the authenticated live turn. The N's direct writes are
/// replayed on the trunk as it is now, so a `spec` commit earlier in the turn (which moves the
/// trunk) does not shield a later direct write. Example: spec edit, then Edit -> restored.
pub async fn inspect(
    workspace: &Path,
    before: Baseline,
    kind: AgentKind,
    session: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Findings> {
    let mut finding = Findings::default();
    let tree = &before.tree;
    let changed = tree.dirty().await?;
    let edits = explicit_writes(workspace, tree, kind, session, start, end).await;
    let head = tree.head().await?;
    for path in changed
        .into_iter()
        .filter(|path| !before.dirty.contains(path))
    {
        let restored = if let Some(edits) = edits.get(&path)
            && safe_document(tree, &path)
        {
            restore_exact(tree, &head, &path, edits)
                .await
                .unwrap_or(false)
        } else {
            false
        };
        if restored {
            finding.restored.push(path);
        } else {
            finding.observed.push(path);
        }
    }
    Ok(finding)
}

/// A provider operation that supplies enough data to reproduce its exact write.
enum Write {
    /// A complete file body.
    Full(String),
    /// A replacement authorized by the provider tool input.
    Edit {
        /// Segment from the previous content.
        old: String,
        /// Replacement segment written by the tool.
        new: String,
        /// Whether the tool replaces every occurrence.
        all: bool,
    },
}

/// Read explicit Edit and Write calls from the turn's transcript in original order.
async fn explicit_writes(
    workspace: &Path,
    tree: &AuditTree,
    kind: AgentKind,
    session: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> BTreeMap<String, Vec<Write>> {
    let reads = match session_stream::locate_session_file(kind, session).await {
        Some(path) => super::nmk_usage::tail(&path, AUDIT_BYTES).await,
        None => None,
    };
    let mut writes: BTreeMap<String, Vec<Write>> = BTreeMap::new();
    let Some(bytes) = reads else { return writes };
    for line in bytes.split(|byte| *byte == b'\n') {
        let Ok(event) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let Some(when) = event["timestamp"]
            .as_str()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        else {
            continue;
        };
        if when < start || when > end {
            continue;
        }
        if kind == AgentKind::Claude && event["type"] == "assistant" {
            if let Some(content) = event["message"]["content"].as_array() {
                for item in content.iter().filter(|item| item["type"] == "tool_use") {
                    capture(
                        workspace,
                        tree,
                        item["name"].as_str(),
                        &item["input"],
                        &mut writes,
                    );
                }
            }
        } else if kind == AgentKind::Codex && event["type"] == "response_item" {
            let call = &event["payload"];
            if call["type"] == "custom_tool_call"
                && call["name"] == "apply_patch"
                && let Some(patch) = call["input"].as_str()
            {
                capture_patch(workspace, tree, patch, &mut writes);
            }
            if call["type"] == "function_call"
                && let Some(arguments) = call["arguments"].as_str()
                && let Ok(input) = serde_json::from_str::<Value>(arguments)
            {
                capture(workspace, tree, call["name"].as_str(), &input, &mut writes);
            }
        }
    }
    writes
}

/// Record an explicit file write with known contents, e.g. Claude Edit of a tracked spec.
fn capture(
    workspace: &Path,
    tree: &AuditTree,
    tool: Option<&str>,
    input: &Value,
    writes: &mut BTreeMap<String, Vec<Write>>,
) {
    let Some(path) = input["file_path"].as_str() else {
        return;
    };
    let absolute = workspace.join(path);
    let Some(relative) = absolute
        .strip_prefix(tree.root())
        .ok()
        .and_then(Path::to_str)
    else {
        return;
    };
    if !safe_document(tree, relative) {
        return;
    }
    let write = match tool {
        Some("Write" | "write_file") => input["content"]
            .as_str()
            .map(|value| Write::Full(value.to_owned())),
        Some("Edit" | "edit_file") => input["old_string"]
            .as_str()
            .zip(input["new_string"].as_str())
            .map(|(old, new)| Write::Edit {
                old: old.to_owned(),
                new: new.to_owned(),
                all: input["replace_all"].as_bool().unwrap_or(false),
            }),
        _ => None,
    };
    if let Some(write) = write {
        writes.entry(relative.to_owned()).or_default().push(write);
    }
}

/// Reproduce ordinary update hunks. Other edit shapes remain visible in the audit report.
fn capture_patch(
    workspace: &Path,
    tree: &AuditTree,
    patch: &str,
    applied: &mut BTreeMap<String, Vec<Write>>,
) {
    let mut path: Option<String> = None;
    let mut hunk = (String::new(), String::new());
    let mut writes = Vec::new();
    for line in patch.lines().chain(std::iter::once("*** End Patch")) {
        if line.starts_with("*** ") || line.starts_with("@@") {
            if let Some(file) = &path
                && !hunk.0.is_empty()
            {
                writes.push((
                    file.clone(),
                    Write::Edit {
                        old: std::mem::take(&mut hunk.0),
                        new: std::mem::take(&mut hunk.1),
                        all: false,
                    },
                ));
            }
            if line.starts_with("*** ") {
                path = line.strip_prefix("*** Update File: ").and_then(|name| {
                    let absolute = workspace.join(name);
                    let relative = absolute.strip_prefix(tree.root()).ok()?.to_str()?;
                    safe_document(tree, relative).then(|| relative.to_owned())
                });
            }
            hunk = (String::new(), String::new());
        } else if path.is_some()
            && let Some(prefix) = line.as_bytes().first()
            && matches!(prefix, b' ' | b'-' | b'+')
        {
            if *prefix != b'+' {
                hunk.0.push_str(&line[1..]);
                hunk.0.push('\n');
            }
            if *prefix != b'-' {
                hunk.1.push_str(&line[1..]);
                hunk.1.push('\n');
            }
        }
    }
    for (path, write) in writes {
        applied.entry(path).or_default().push(write);
    }
}

/// Constrain writes to Markdown below the N's repository's requirement root (its `gsdv-spec/`
/// or the spec checkout). Example: "ps/x/root.md" in a checkout -> true; "../a.md" -> false.
fn safe_document(tree: &AuditTree, relative: &str) -> bool {
    let path = Path::new(relative);
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
        && path.extension().is_some_and(|ext| ext == "md")
        && tree.root().join(path).starts_with(tree.spec())
}

/// Reproduce the provider's writes from the file committed at `head` and restore only an
/// exact match. Example: one Edit of a tracked spec -> the committed bytes come back.
async fn restore_exact(tree: &AuditTree, head: &str, path: &str, writes: &[Write]) -> Result<bool> {
    let committed = match tree {
        AuditTree::Repo(repo) => {
            nmk_git::git_raw(repo, &["show", &format!("{head}:{path}")], &[]).await?
        }
        AuditTree::Checkout { repo, checkout } => {
            spec_source::committed(repo, checkout, path).await?
        }
    };
    if committed.len() as u64 > AUDIT_BYTES {
        return Ok(false);
    }
    let mut expected = String::from_utf8(committed)?;
    for write in writes {
        match write {
            Write::Full(text) => expected.clone_from(text),
            Write::Edit { old, new, all } => {
                if old.is_empty()
                    || !expected.contains(old)
                    || (!all && expected.matches(old).count() != 1)
                {
                    return Ok(false);
                }
                expected = expected.replace(old, new);
            }
        }
    }
    let root = tree.root();
    let working = root.join(path);
    // An editor or another process may have changed the same file. Preserve those bytes.
    if !tokio::fs::symlink_metadata(&working)
        .await?
        .file_type()
        .is_file()
        || !tokio::fs::canonicalize(&working)
            .await?
            .starts_with(tokio::fs::canonicalize(root).await?)
        || tokio::fs::metadata(&working).await?.len() != expected.len() as u64
        || tokio::fs::read(&working).await? != expected.as_bytes()
        || tree.head().await? != head
    {
        return Ok(false);
    }
    let repo = match tree {
        AuditTree::Checkout { repo, checkout } => {
            // The private index matches the checkout's commit: take the committed bytes back.
            spec_source::restore(repo, checkout, path).await?;
            return Ok(true);
        }
        AuditTree::Repo(repo) => repo,
    };
    let (unstaged, _, _) =
        nmk_git::git_exit(repo, &["diff", "--cached", "--quiet", "--", path], &[]).await?;
    if !unstaged {
        return Ok(false);
    }
    nmk_git::git(
        repo,
        &["restore", "--worktree", "--source", head, "--", path],
        &[],
    )
    .await?;
    Ok(true)
}
