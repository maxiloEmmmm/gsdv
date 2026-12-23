//! A former conversation of an NMK agent or K as plain text (`gsdv nmk history`): the end of its
//! CLI's record file, read from the end in blocks (real ones reach tens of MB), what was said
//! and run from the oldest to the newest. Blocking: only on the blocking pool.
mod back;
mod file;
mod row;

use crate::nmk_ledger::Conversation;

/// Text of one page, in bytes: what an agent's shell shows whole, e.g. about 40 entries.
const PAGE_BYTES: usize = 24_000;

/// One page of a conversation, e.g. {entries: ["[12-23 01:10:02] 说：…", …], before: Some(73112)}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// Its entries, oldest first.
    pub entries: Vec<String>,
    /// What to ask for next to read further back; None at the conversation's start.
    pub before: Option<u64>,
}

/// The page of `talk` that ends before position `before` (None: its end); `k` names the K whose
/// conversation it is. Example: ({Codex, "0199…"}, None, None) -> its last 24 KB; (…, None,
/// Some(73112)) -> the 24 KB before those; a file that is gone -> Err with its CLI and session.
pub fn page(talk: &Conversation, k: Option<&str>, before: Option<u64>) -> Result<Page, String> {
    let found = file::find(talk, k)
        .ok_or_else(|| format!("找不到这段对话的记录文件（{} {}）", talk.cli, talk.session))?;
    read(&found, before).map_err(|error| format!("{}: {error}", found.path.display()))
}

/// Read rows backwards until a page is full; a row is shown whole or left for the next page.
/// Example: a 28 MB file -> its last few hundred KB read.
fn read(found: &file::Found, before: Option<u64>) -> std::io::Result<Page> {
    let mut lines = back::Lines::open(&found.path, found.start, before)?;
    let mut newest_first: Vec<Vec<String>> = Vec::new();
    let (mut size, mut oldest) = (0, None);
    while let Some((at, line)) = lines.previous()? {
        let entries = row::entries(&line);
        if entries.is_empty() {
            continue;
        }
        size += entries.iter().map(|entry| entry.len() + 1).sum::<usize>();
        if size > PAGE_BYTES && oldest.is_some() {
            return Ok(Page {
                entries: newest_first.into_iter().rev().flatten().collect(),
                before: oldest,
            });
        }
        oldest = Some(at);
        newest_first.push(entries);
    }
    Ok(Page {
        entries: newest_first.into_iter().rev().flatten().collect(),
        before: None,
    })
}
