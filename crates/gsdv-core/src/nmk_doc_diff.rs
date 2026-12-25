//! The track-changes view of one document change, the same Markdown in the TUI and the GUI:
//! the edited node's new document reads top to bottom as usual, inserted text marked
//! [`markdoc::track::INS_OPEN`] (green) and deleted text marked [`markdoc::track::DEL_OPEN`]
//! (red, struck) inline where it was. Lines are compared first; inside a changed line only the
//! changed characters are marked, near runs merged; a mostly rewritten line shows whole. Above
//! it only the writer's reason in bold and, muted, the node, the time and what the commit added
//! against what the user typed. Pure functions; the comparison runs off the drain.
use crate::data::AppLanguage;
use crate::i18n::text;
use crate::nmk_doc_change::NmkDocChange;
use markdoc::track::{DEL_CLOSE, DEL_OPEN, INS_CLOSE, INS_OPEN};
use similar::{Algorithm, DiffOp, capture_diff_slices};

/// One file a spec commit wrote, before and after; a created file has an empty `old`.
#[derive(Debug, Clone, Default)]
pub struct DocVersions {
    /// The text before the commit.
    pub old: String,
    /// The text after the commit.
    pub new: String,
}

/// What is known of a revision, e.g. Reading until git answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionState {
    /// Git and the comparison still run.
    Reading,
    /// Git could not read the commit: the error, e.g. "git cat-file: bad object 3f2a…".
    Unreadable(String),
    /// The marked document, split where the reader should land.
    Read {
        /// The unchanged text before the block holding the first change, e.g. "## 导出\n".
        lead: String,
        /// From that block on, e.g. "导出 <del>CSV 和 Excel</del><ins>CSV</ins>。\n"; empty when
        /// no text changed.
        changes: String,
    },
}

/// The document change shown in the center, e.g. row 17, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    /// The feed row as it was when opened.
    pub row: NmkDocChange,
    /// Its revision.
    pub state: RevisionState,
}

/// The Markdown a front end shows, split where the reader should land (a front end scrolls to
/// `changes` when `head` is long).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RevisionText {
    /// Header and unchanged lead, e.g. "**导出只保留 CSV**\n\n> 导出按钮 · 10:22 · …\n\n## 导出\n".
    pub head: String,
    /// From the block of the first change on; empty when there is none.
    pub changes: String,
}

impl Revision {
    /// What tells one shown text from another: the row and how far it is read. Example: row 17
    /// reading -> (17, 0); read -> (17, 2).
    pub fn stamp(&self) -> (u64, u8) {
        let state = match self.state {
            RevisionState::Reading => 0,
            RevisionState::Unreadable(_) => 1,
            RevisionState::Read { .. } => 2,
        };
        (self.row.id, state)
    }

    /// The file it changed, in the repository of `workspace`; None when it wrote none. Example:
    /// "/w" -> Some("/w/svc/a/gsdv-spec/ps/a.b/root.md").
    pub fn document(&self, workspace: &std::path::Path) -> Option<std::path::PathBuf> {
        let file = self.row.paths.first()?;
        Some(workspace.join(&self.row.repo).join(file))
    }

    /// The Markdown both front ends show. Example: 「超时 30 秒。」 -> 「超时 60 秒。」 -> head
    /// "**改超时**\n\n> 设置 · 10:22 · …\n\n", changes "超时 <del>3</del><ins>6</ins>0 秒。\n";
    /// still reading -> head "…\n\n正在读取改动…\n".
    pub fn text(&self, language: AppLanguage) -> RevisionText {
        let mut head = self.header(language);
        let mut marked = String::new();
        match &self.state {
            RevisionState::Reading => {
                head.push_str(text(language, "Reading the change…"));
                head.push('\n');
            }
            RevisionState::Unreadable(error) => head.push_str(&format!("{}\n", plain(error))),
            RevisionState::Read { changes, .. } if changes.is_empty() => {
                head.push_str(text(language, "No text changed in this commit"));
                head.push('\n');
            }
            RevisionState::Read { lead, changes } => {
                head.push_str(lead);
                marked.clone_from(changes);
            }
        }
        RevisionText {
            head,
            changes: marked,
        }
    }

    /// The reason in bold, then, muted, the node, the local time and the commit's size against
    /// the user's words. Example: -> "**导出只保留 CSV**\n\n> 导出按钮 · 10:22 · 你说了 38 字 → +346
    /// 字 (9×)，新增 step 0\n\n".
    fn header(&self, language: AppLanguage) -> String {
        format!(
            "**{}**\n\n> {} · {} · {}\n\n",
            plain(&self.row.why),
            plain(&self.row.label),
            clock(self.row.at),
            self.row.growth.text(language)
        )
    }
}

/// Unchanged characters between two changes up to which both join one run, e.g. 2.
const JOIN_GAP: usize = 2;

/// Share of a line that, once changed, shows the line whole (old struck, new green), e.g. 0.6.
const REWRITTEN: f32 = 0.6;

/// The revision of a row from the files its commit wrote.
/// Example: 「超时 30 秒。」 -> 「超时 60 秒。」 -> Read{lead: "", changes: "超时
/// <del>3</del><ins>6</ins>0 秒。\n"}; the same text twice -> Read with no changes.
pub fn tracked(row: &NmkDocChange, files: &[DocVersions]) -> RevisionState {
    let mut lines: Vec<String> = Vec::new();
    let mut first: Option<usize> = None;
    for file in files {
        let (old, new) = (
            node_text(&file.old, &row.label),
            node_text(&file.new, &row.label),
        );
        if !lines.is_empty() {
            lines.push(String::new());
        }
        let start = lines.len();
        let (marked, changed) = track_lines(&old, &new);
        if first.is_none() {
            first = changed.map(|at| start + at);
        }
        lines.extend(marked);
    }
    let Some(first) = first else {
        return RevisionState::Read {
            lead: String::new(),
            changes: String::new(),
        };
    };
    // Land on the start of the block (paragraph, list, heading) that holds the first change.
    let cut = (0..=first)
        .rev()
        .find(|&at| at == 0 || lines[at - 1].trim().is_empty() || is_heading(&lines[at]))
        .unwrap_or(0);
    RevisionState::Read {
        lead: join(&lines[..cut]),
        changes: join(&lines[cut..]),
    }
}

/// Local time of a commit: hour and minute today, with the date before today.
/// Example: today 10:22 -> "10:22"; yesterday -> "12-16 10:22".
fn clock(ms: u64) -> String {
    use chrono::{Local, TimeZone};
    let Some(at) = Local.timestamp_millis_opt(ms as i64).single() else {
        return String::new();
    };
    if at.date_naive() == Local::now().date_naive() {
        at.format("%H:%M").to_string()
    } else {
        at.format("%m-%d %H:%M").to_string()
    }
}

/// Plain text made literal in Markdown: every ASCII punctuation character backslash-escaped
/// (CommonMark allows it for all of them). Example: `JSON（~/.todo.json）` ->
/// `JSON（\~\/\.todo\.json）`, whose `~` no longer starts a strikethrough.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Lines joined back into Markdown with a trailing newline; empty for none.
/// Example: ["a", "b"] -> "a\nb\n".
fn join(lines: &[String]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The part of a document that is the node `label`: its `## [ ]id label` step section up to
/// the next heading of its level or above; the whole text when no such step heading exists.
/// Example: ("# T\n## [ ]ab12cd 存储\n正文\n## [ ]cd34ef 其他\n", "存储") -> "## [ ]ab12cd 存储\n正文\n".
fn node_text(text: &str, label: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let found = lines.iter().position(|line| {
        heading_level(line).is_some_and(|_| {
            let title = line.trim_start_matches('#').trim();
            ["[ ]", "[x]", "[X]"].iter().any(|box_| {
                title
                    .strip_prefix(box_)
                    .and_then(|rest| rest.split_once(' '))
                    .is_some_and(|(_, name)| name.trim() == label)
            })
        })
    });
    let Some(start) = found else {
        return text.to_owned();
    };
    let level = heading_level(lines[start]).unwrap_or(1);
    let mut fence = false;
    let end = (start + 1..lines.len())
        .find(|&at| {
            let trimmed = lines[at].trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fence = !fence;
            }
            !fence && heading_level(lines[at]).is_some_and(|other| other <= level)
        })
        .unwrap_or(lines.len());
    lines[start..end]
        .iter()
        .map(|line| format!("{line}\n"))
        .collect()
}

/// A Markdown ATX heading's level, e.g. "### 待定" -> Some(3); "#标签" -> None.
fn heading_level(line: &str) -> Option<usize> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && (rest.is_empty() || rest.starts_with(' '))).then_some(level)
}

/// Whether a line is a heading, e.g. "## 甲" -> true.
fn is_heading(line: &str) -> bool {
    heading_level(line).is_some()
}

/// The new text's lines with the changes marked, and the index of the first changed line.
/// Lines inside a fenced code block are never marked (marks would show as text there): new
/// code lines stay, removed ones go. Example: ("甲\n乙\n", "甲\n丙\n") -> (["甲", "<del>乙</del>
/// <ins>丙</ins>"], Some(1)).
fn track_lines(old: &str, new: &str) -> (Vec<String>, Option<usize>) {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let old_code = fenced(&old);
    let new_code = fenced(&new);
    let mut out = Vec::new();
    let mut first = None;
    let mut changed = |out: &mut Vec<String>, line: String| {
        first.get_or_insert(out.len());
        out.push(line);
    };
    for op in capture_diff_slices(Algorithm::Myers, &old, &new) {
        let (gone, came) = match op {
            DiffOp::Equal { new_index, len, .. } => {
                out.extend(
                    new[new_index..new_index + len]
                        .iter()
                        .map(|l| l.to_string()),
                );
                continue;
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => (old_index..old_index + old_len, 0..0),
            DiffOp::Insert {
                new_index, new_len, ..
            } => (0..0, new_index..new_index + new_len),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => (
                old_index..old_index + old_len,
                new_index..new_index + new_len,
            ),
        };
        // Replaced lines pair up in order; the rest are removed or inserted whole.
        let pairs = gone.len().min(came.len());
        for at in 0..gone.len().max(came.len()) {
            let was = (at < gone.len()).then(|| gone.start + at);
            let now = (at < came.len()).then(|| came.start + at);
            match (was, now) {
                (Some(was), Some(now)) if at < pairs && !old_code[was] && !new_code[now] => {
                    changed(&mut out, changed_line(old[was], new[now]));
                }
                (was, now) => {
                    if let Some(was) = was.filter(|was| !old_code[*was]) {
                        changed(&mut out, whole(old[was], DEL_OPEN, DEL_CLOSE));
                    }
                    if let Some(now) = now {
                        if new_code[now] {
                            out.push(new[now].to_owned());
                        } else {
                            changed(&mut out, whole(new[now], INS_OPEN, INS_CLOSE));
                        }
                    }
                }
            }
        }
    }
    (out, first)
}

/// Which lines lie in a fenced code block, fences included.
/// Example: ["a", "```", "b", "```"] -> [false, true, true, true].
fn fenced(lines: &[&str]) -> Vec<bool> {
    let mut open = false;
    lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                open = !open;
                return true;
            }
            open
        })
        .collect()
}

/// A line split into its block prefix (indent, heading hashes, list or quote marker, a step's
/// checkbox and ID) and its inline text, which alone is marked.
/// Example: "- [ ] 甲" -> ("- [ ] ", "甲"); "## [ ]ab12cd 存储" -> ("## [ ]ab12cd ", "存储").
fn split_prefix(line: &str) -> (&str, &str) {
    let mut at = line.len() - line.trim_start().len();
    let rest = &line[at..];
    if let Some(level) = heading_level(rest) {
        at += level;
        at += line[at..].len() - line[at..].trim_start().len();
        // A step heading's checkbox and ID belong to the structure, not the title.
        let title = &line[at..];
        if let Some(id) = ["[ ]", "[x]", "[X]"]
            .iter()
            .find_map(|box_| title.strip_prefix(box_))
            .and_then(|after| after.split_once(' ').map(|(id, _)| id))
        {
            at += 3 + id.len() + 1;
        }
        return (&line[..at], &line[at..]);
    }
    loop {
        let rest = &line[at..];
        let marker = ["- ", "* ", "+ ", "> ", "[ ] ", "[x] ", "[X] "]
            .iter()
            .find(|marker| rest.starts_with(*marker))
            .map(|marker| marker.len())
            .or_else(|| {
                let digits = rest.chars().take_while(char::is_ascii_digit).count();
                (digits > 0 && rest[digits..].starts_with(". ")).then_some(digits + 2)
            });
        match marker {
            Some(len) => at += len,
            None => return (&line[..at], &line[at..]),
        }
    }
}

/// A whole line marked, its block prefix kept outside the mark; a line with no inline text
/// stays as is. Example: ("- 甲", INS) -> "- <ins>甲</ins>"; ("", INS) -> "".
fn whole(line: &str, open: &str, close: &str) -> String {
    let (prefix, inline) = split_prefix(line);
    if inline.trim().is_empty() {
        return line.to_owned();
    }
    format!("{prefix}{open}{inline}{close}")
}

/// A changed line: the new line with the changed characters marked inline. Runs closer than
/// [`JOIN_GAP`] unchanged characters join; a line more than [`REWRITTEN`] changed shows the
/// old text struck then the new text; a line whose block kind changed, or that was or became
/// blank, shows the old line struck and then the new line below.
/// Example: ("123 456 67777", "123 4x6 67777") -> "123 4<del>5</del><ins>x</ins>6 67777".
fn changed_line(old: &str, new: &str) -> String {
    let (old_prefix, was) = split_prefix(old);
    let (new_prefix, now) = split_prefix(new);
    if was.trim().is_empty() {
        return whole(new, INS_OPEN, INS_CLOSE);
    }
    if now.trim().is_empty() || old_prefix.trim() != new_prefix.trim() {
        let new = whole(new, INS_OPEN, INS_CLOSE);
        return format!("{}\n{new}", whole(old, DEL_OPEN, DEL_CLOSE));
    }
    let rewritten = format!("{new_prefix}{DEL_OPEN}{was}{DEL_CLOSE} {INS_OPEN}{now}{INS_CLOSE}");
    let was: Vec<char> = was.chars().collect();
    let now: Vec<char> = now.chars().collect();
    let runs = runs(&was, &now);
    let same: usize = runs
        .iter()
        .map(|run| match run {
            Run::Same(text) => text.chars().count(),
            Run::Changed(..) => 0,
        })
        .sum();
    let total = was.len().max(now.len()).max(1);
    if 1.0 - same as f32 / total as f32 > REWRITTEN {
        return rewritten;
    }
    let mut out = new_prefix.to_owned();
    for run in runs {
        match run {
            Run::Same(text) => out.push_str(&text),
            Run::Changed(gone, came) => {
                if !gone.is_empty() {
                    out.push_str(&format!("{DEL_OPEN}{gone}{DEL_CLOSE}"));
                }
                if !came.is_empty() {
                    out.push_str(&format!("{INS_OPEN}{came}{INS_CLOSE}"));
                }
            }
        }
    }
    out
}

/// A stretch of a changed line: unchanged text, or (removed, inserted) text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Run {
    /// Text in both, e.g. "123 4".
    Same(String),
    /// Removed and inserted text at one place, e.g. ("5", "x").
    Changed(String, String),
}

/// The character diff of two line texts as runs, two changes at most [`JOIN_GAP`] apart joined
/// into one (the text between them counts as removed and inserted).
/// Example: ("abcdef", "aXcYef") -> [Same("a"), Changed("bcd", "XcY"), Same("ef")].
fn runs(was: &[char], now: &[char]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, was, now) {
        let (gone, came): (String, String) = match op {
            DiffOp::Equal { old_index, len, .. } => {
                out.push(Run::Same(was[old_index..old_index + len].iter().collect()));
                continue;
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => (
                was[old_index..old_index + old_len].iter().collect(),
                String::new(),
            ),
            DiffOp::Insert {
                new_index, new_len, ..
            } => (
                String::new(),
                now[new_index..new_index + new_len].iter().collect(),
            ),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => (
                was[old_index..old_index + old_len].iter().collect(),
                now[new_index..new_index + new_len].iter().collect(),
            ),
        };
        // Join with the change before when only a short unchanged gap parts them.
        let gap = match out.as_slice() {
            [.., Run::Changed(..), Run::Same(gap)] if gap.chars().count() <= JOIN_GAP => {
                Some(gap.clone())
            }
            _ => None,
        };
        match (gap, out.last_mut()) {
            (Some(gap), _) => {
                out.pop();
                if let Some(Run::Changed(before_gone, before_came)) = out.last_mut() {
                    before_gone.push_str(&gap);
                    before_gone.push_str(&gone);
                    before_came.push_str(&gap);
                    before_came.push_str(&came);
                }
            }
            (None, Some(Run::Changed(before_gone, before_came))) => {
                before_gone.push_str(&gone);
                before_came.push_str(&came);
            }
            _ => out.push(Run::Changed(gone, came)),
        }
    }
    out
}
