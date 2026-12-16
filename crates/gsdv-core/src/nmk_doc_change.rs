//! The document change feed: one ledger row per spec commit an N made, with the N's one-line
//! reason (`--why`). The user reads it newest first under the reply list and opens a row to see
//! its diff in the right panel; nothing waits on it. Rows are written only by
//! [`NmkState::record_doc_change`]; `read` only by [`NmkState::mark_doc_change_read`].
use crate::nmk_model::NmkState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Rows the ledger keeps; older ones fall off, e.g. the 201st commit drops the oldest row.
pub const KEEP: usize = 200;

/// Longest `--why` in characters, e.g. a 121-character reason is refused.
pub const WHY_CHARS: usize = 120;

/// One spec commit of an N, e.g. n-…-ner8 edited 「导出按钮」 at 3f2a1b0c "导出只保留 CSV".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkDocChange {
    /// Feed identity, increasing with each row, e.g. 17.
    pub id: u64,
    /// Unix milliseconds of the commit, e.g. 1765400613000.
    pub at: u64,
    /// The N that committed, e.g. "n-ws".
    pub n: String,
    /// What the row names: the edited node's title, or the new node's for a creating edit,
    /// e.g. "导出按钮".
    pub label: String,
    /// The repository written, workspace-relative, e.g. "svc/a"; "" for the root repository.
    pub repo: PathBuf,
    /// The spec commit, e.g. "3f2a1b0c…".
    pub commit: String,
    /// Repository-relative files the commit wrote, e.g. ["gsdv-spec/p001/t001.md"].
    pub paths: Vec<String>,
    /// The N's one-line reason, e.g. "导出只保留 CSV".
    pub why: String,
    /// The user opened its diff once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read: bool,
}

/// What a new row carries before the ledger numbers it.
#[derive(Debug, Clone)]
pub struct NewDocChange {
    /// The N that committed.
    pub n: String,
    /// Node title the row names.
    pub label: String,
    /// Repository, workspace-relative.
    pub repo: PathBuf,
    /// The spec commit.
    pub commit: String,
    /// Files the commit wrote.
    pub paths: Vec<String>,
    /// The N's reason.
    pub why: String,
}

/// Check an N's `--why`: one line, not blank, at most [`WHY_CHARS`] characters.
/// Example: " 导出只保留 CSV " -> Ok("导出只保留 CSV"); "" -> Err; "a\nb" -> Err.
pub fn check_why(why: Option<&str>) -> Result<String, String> {
    let why = why.map(str::trim).unwrap_or_default();
    if why.is_empty() {
        return Err(format!(
            "--why TEXT is required on every spec write: one plain line (at most {WHY_CHARS} characters) telling the user what changed and why, e.g. --why \"导出只保留 CSV，Excel 用户另开 step\""
        ));
    }
    if why.contains('\n') {
        return Err("--why is one line".into());
    }
    if why.chars().count() > WHY_CHARS {
        return Err(format!("--why is at most {WHY_CHARS} characters"));
    }
    Ok(why.to_owned())
}

impl NmkState {
    /// Append one row (the only writer of rows), dropping the oldest beyond [`KEEP`]; returns
    /// its ID. Example: an empty feed -> 1; a feed whose newest row is 16 -> 17.
    pub fn record_doc_change(&mut self, row: NewDocChange, at: u64) -> u64 {
        let id = self.doc_changes.back().map_or(1, |last| last.id + 1);
        self.doc_changes.push_back(NmkDocChange {
            id,
            at,
            n: row.n,
            label: row.label,
            repo: row.repo,
            commit: row.commit,
            paths: row.paths,
            why: row.why,
            read: false,
        });
        while self.doc_changes.len() > KEEP {
            self.doc_changes.pop_front();
        }
        id
    }

    /// Mark row `id` read (the only writer of `read`); true when it changed.
    /// Example: unread row 17 -> true; again -> false; an unknown ID -> false.
    pub fn mark_doc_change_read(&mut self, id: u64) -> bool {
        self.doc_changes
            .iter_mut()
            .find(|row| row.id == id)
            .is_some_and(|row| !std::mem::replace(&mut row.read, true))
    }

    /// The row with `id`, e.g. 17 -> that commit's row.
    pub fn doc_change(&self, id: u64) -> Option<&NmkDocChange> {
        self.doc_changes.iter().find(|row| row.id == id)
    }

    /// The feed newest first, as the reply area lists it.
    pub fn doc_changes_newest(&self) -> impl Iterator<Item = &NmkDocChange> {
        self.doc_changes.iter().rev()
    }

    /// Rows the user has not opened, e.g. 2 for two fresh commits.
    pub fn unread_doc_changes(&self) -> usize {
        self.doc_changes.iter().filter(|row| !row.read).count()
    }
}

impl NmkDocChange {
    /// The feed line without its age: who and why, e.g. "导出按钮：导出只保留 CSV".
    pub fn line(&self) -> String {
        format!("{}：{}", self.label, self.why)
    }

    /// The right panel's Markdown for this row and the commit's diff text, e.g. a title, the
    /// reason, where it was committed and one `diff` block.
    pub fn markdown(&self, diff: &str) -> String {
        let short = &self.commit[..self.commit.len().min(8)];
        let repo = if self.repo.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            self.repo.display().to_string()
        };
        let body = if diff.trim().is_empty() {
            "（这次提交没有文本差异）".to_owned()
        } else {
            format!("```diff\n{}\n```", diff.trim_end())
        };
        format!(
            "## {}\n\n{}\n\n`{repo}` · `{short}` · {}\n\n{body}\n",
            self.label,
            self.why,
            crate::file_sink::local_stamp(self.at)
        )
    }
}
