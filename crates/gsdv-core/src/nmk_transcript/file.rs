//! Where a conversation is recorded and where its own part starts: a Codex thread's rollout (a
//! K's begins with a copy of its M's), a Claude session's file, or the file of a K's subagent,
//! which only its `nmk --as kNN` commands tell from the others.
use crate::agent::AgentKind;
use crate::nmk_ledger::Conversation;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Result};
use std::path::{Path, PathBuf};

/// A record file, e.g. {rollout-…-01a2….jsonl, start: 312400}.
pub(super) struct Found {
    /// The file.
    pub(super) path: PathBuf,
    /// Where the conversation's own rows begin, e.g. 0.
    pub(super) start: u64,
}

/// The file of `talk`, of K `k` in it when given; None when it is gone. Example: ({Claude,
/// "5d1c…"}, Some("k13")) -> <project>/5d1c…/subagents/agent-….jsonl.
pub(super) fn find(talk: &Conversation, k: Option<&str>) -> Option<Found> {
    let path = crate::session_stream::session_file_blocking(talk.cli, &talk.session)?;
    match (talk.cli, k) {
        (AgentKind::Claude, Some(k)) => Some(Found {
            path: subagent_file(&path.with_extension("").join("subagents"), k)?,
            start: 0,
        }),
        (AgentKind::Codex, Some(_)) => {
            let start = own_start(&path, &talk.session).unwrap_or(0);
            Some(Found { path, start })
        }
        (_, None) => Some(Found { path, start: 0 }),
    }
}

/// The newest file in `folder` whose agent ran commands as K `k`. Example: ("…/subagents",
/// "k1") -> the one with `nmk --as k1 inbox`, not the one with `--as k13`.
fn subagent_file(folder: &Path, k: &str) -> Option<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .map(|path| (path.metadata().and_then(|meta| meta.modified()).ok(), path))
        .collect();
    files.sort();
    let name = format!("nmk --as {k} ");
    let theirs = |path: &PathBuf| {
        first_row(path, |line| holds(line, name.as_bytes())).is_ok_and(|at| at.is_some())
    };
    files
        .into_iter()
        .rev()
        .map(|(_, path)| path)
        .find(|path| theirs(path))
}

/// Where the own rows of a K's Codex thread `id` begin: its rollout starts with a copy of the
/// M's conversation, and only the K's own rows name its thread. Example: 96 copied rows -> the
/// position of row 97; a thread without a copy -> 0.
fn own_start(path: &Path, id: &str) -> Result<u64> {
    let mut first = String::new();
    BufReader::new(File::open(path)?).read_line(&mut first)?;
    let copied = serde_json::from_str::<Value>(&first)
        .is_ok_and(|row| !row["payload"]["forked_from_id"].is_null());
    if !copied {
        return Ok(0);
    }
    let own = format!("\"thread_id\":\"{id}\"");
    Ok(first_row(path, |line| holds(line, own.as_bytes()))?.unwrap_or(0))
}

/// Position of the first line of `path` that `wanted` accepts, read line by line. Example: "a\n
/// b\n" asked for b -> Some(2); none -> None.
fn first_row(path: &Path, wanted: impl Fn(&[u8]) -> bool) -> Result<Option<u64>> {
    let mut lines = BufReader::new(File::open(path)?);
    let (mut at, mut line) = (0, Vec::new());
    loop {
        line.clear();
        let read = lines.read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(None);
        }
        if wanted(&line) {
            return Ok(Some(at));
        }
        at += read as u64;
    }
}

/// Whether `line` holds `text`. Example: ("nmk --as k13 inbox", "--as k13 ") -> true.
fn holds(line: &[u8], text: &[u8]) -> bool {
    line.windows(text.len()).any(|part| part == text)
}
