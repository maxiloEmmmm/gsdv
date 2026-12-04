//! Audit requirement edits using the same N's provider transcript and the shared checkout.

use super::{agent::AgentKind, nmk_git, nmk_trunk, nmk_worktree, session_stream};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Bound reads of provider transcripts and requirement files.
const AUDIT_BYTES: u64 = 2 * 1024 * 1024;

/// Shared checkout before an N turn, e.g. notes already modified by the user.
pub(crate) struct Baseline {
    /// Repository root used for all Git paths.
    repo: PathBuf,
    /// Exact committed source tree at the start of the turn.
    head: String,
    /// Paths already dirty before the provider wrote.
    dirty: BTreeSet<String>,
}

/// Audit findings after one N turn.
#[derive(Debug, Default)]
pub(crate) struct Findings {
    /// Requirement files restored after reproducing the N's writes exactly.
    pub restored: Vec<String>,
    /// Newly dirty paths whose bytes cannot be attributed exclusively to this N.
    pub observed: Vec<String>,
}

/// Capture branch and dirty state before work, without entering the app event loop.
pub(crate) async fn baseline(workspace: &Path) -> Result<Baseline> {
    let repo = nmk_worktree::repo_root(workspace)
        .await
        .context("missing workspace repo")?;
    let head = nmk_git::git(&repo, &["rev-parse", "HEAD"], &[]).await?;
    let dirty = nmk_trunk::status(&repo).await?.into_iter().collect();
    Ok(Baseline { repo, head, dirty })
}

/// Review only new changes made during the authenticated live turn.
pub(crate) async fn inspect(
    workspace: &Path,
    before: Baseline,
    kind: AgentKind,
    session: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Findings> {
    let mut finding = Findings::default();
    let changed = nmk_trunk::status(&before.repo).await?;
    let edits = explicit_writes(workspace, &before.repo, kind, session, start, end).await;
    let same_head = nmk_git::git(&before.repo, &["rev-parse", "HEAD"], &[]).await? == before.head;
    for path in changed
        .into_iter()
        .filter(|path| !before.dirty.contains(path))
    {
        let restored = if same_head
            && let Some(edits) = edits.get(&path)
            && safe_document(workspace, &before.repo, &path)
        {
            restore_exact(&before, &path, edits).await.unwrap_or(false)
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
    repo: &Path,
    kind: AgentKind,
    session: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> BTreeMap<String, Vec<Write>> {
    let reads = async {
        let path = session_stream::locate_session_file(kind, session).await?;
        let mut file = tokio::fs::File::open(path).await.ok()?;
        let length = file.seek(std::io::SeekFrom::End(0)).await.ok()?;
        let offset = length.saturating_sub(AUDIT_BYTES);
        file.seek(std::io::SeekFrom::Start(offset)).await.ok()?;
        let mut bytes = Vec::new();
        file.take(length - offset)
            .read_to_end(&mut bytes)
            .await
            .ok()?;
        Some(bytes)
    }
    .await;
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
                        repo,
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
                capture_patch(workspace, repo, patch, &mut writes);
            }
            if call["type"] == "function_call"
                && let Some(arguments) = call["arguments"].as_str()
                && let Ok(input) = serde_json::from_str::<Value>(arguments)
            {
                capture(workspace, repo, call["name"].as_str(), &input, &mut writes);
            }
        }
    }
    writes
}

/// Record an explicit file write with known contents, e.g. Claude Edit of a tracked spec.
fn capture(
    workspace: &Path,
    repo: &Path,
    tool: Option<&str>,
    input: &Value,
    writes: &mut BTreeMap<String, Vec<Write>>,
) {
    let Some(path) = input["file_path"].as_str() else {
        return;
    };
    let absolute = workspace.join(path);
    let Some(relative) = absolute.strip_prefix(repo).ok().and_then(Path::to_str) else {
        return;
    };
    if !safe_document(workspace, repo, relative) {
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
    repo: &Path,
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
                    let relative = absolute.strip_prefix(repo).ok()?.to_str()?;
                    safe_document(workspace, repo, relative).then(|| relative.to_owned())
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

/// Constrain writes to Markdown below the workspace's own requirement root.
fn safe_document(workspace: &Path, repo: &Path, relative: &str) -> bool {
    let documented = workspace.join("gsdv-spec");
    let path = Path::new(relative);
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
        && path.extension().is_some_and(|ext| ext == "md")
        && repo.join(path).starts_with(documented)
}

/// Reproduce the provider's writes from the committed file and restore only an exact match.
async fn restore_exact(before: &Baseline, path: &str, writes: &[Write]) -> Result<bool> {
    let committed = nmk_git::git_raw(
        &before.repo,
        &["show", &format!("{}:{path}", before.head)],
        &[],
    )
    .await?;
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
    let working = before.repo.join(path);
    // An editor or another process may have changed the same file. Preserve those bytes.
    if !tokio::fs::symlink_metadata(&working)
        .await?
        .file_type()
        .is_file()
        || !tokio::fs::canonicalize(&working)
            .await?
            .starts_with(&before.repo)
        || tokio::fs::metadata(&working).await?.len() != expected.len() as u64
        || tokio::fs::read(&working).await? != expected.as_bytes()
        || nmk_git::git(&before.repo, &["rev-parse", "HEAD"], &[]).await? != before.head
    {
        return Ok(false);
    }
    let (unstaged, _, _) = nmk_git::git_exit(
        &before.repo,
        &["diff", "--cached", "--quiet", "--", path],
        &[],
    )
    .await?;
    if !unstaged {
        return Ok(false);
    }
    nmk_git::git(
        &before.repo,
        &[
            "restore",
            "--worktree",
            "--source",
            &before.head,
            "--",
            path,
        ],
        &[],
    )
    .await?;
    Ok(true)
}
