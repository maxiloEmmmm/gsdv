//! `log [C | --agent ID] [-n N]`: the tail of the workspace's event journal, one compact line
//! per row, newest last. The file is read on the blocking pool, never in the drain.
use super::super::{Handled, Out, refuse};
use crate::nmk_read::{LogFilter, tail};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Rows shown without `-n`.
const DEFAULT_ROWS: usize = 30;
/// Most rows one call shows.
const MAX_ROWS: usize = 500;

/// The blocking read of `log` for the workspace at `workspace`: a job that reads and formats.
/// Example: (/w, Some("c34"), None, Some(5)) -> a job returning the last 5 rows about c34.
pub(super) fn job(
    workspace: &std::path::Path,
    change: Option<String>,
    agent: Option<String>,
    limit: Option<usize>,
) -> Result<Box<dyn FnOnce() -> Handled + Send>, Out> {
    let journal: PathBuf = crate::nmk_worktree::workspace_dir(workspace)
        .ok_or_else(|| refuse("no NMK directory for this workspace (no home directory)"))?
        .join("events.jsonl");
    let filter = LogFilter {
        change,
        agent,
        limit: limit.unwrap_or(DEFAULT_ROWS).clamp(1, MAX_ROWS),
    };
    Ok(Box::new(move || {
        let rows = tail(&journal, &filter)
            .map_err(|error| refuse(format!("cannot read {}: {error}", journal.display())))?;
        let mut text = "日志".to_owned();
        for scope in [filter.change.as_deref(), filter.agent.as_deref()]
            .into_iter()
            .flatten()
        {
            text.push_str(&format!(" · {scope}"));
        }
        text.push_str(&format!(" · 最近 {} 条", rows.len()));
        for row in &rows {
            text.push_str(&format!("\n{}", line(row)));
        }
        Ok(Out {
            text,
            json: json!({"journal": journal, "rows": rows}),
        })
    }))
}

/// One journal row on one line: local time, event, agent, then the other fields.
/// Example: {"time":"2026-12-21T10:00:01.123+08:00","ev":"cmd","agent":"m1:k13","op":"inbox",
/// "ok":false,"error":"…"} -> "12-21 10:00:01 cmd m1:k13 inbox ✗ …".
fn line(row: &Value) -> String {
    let field = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or_default();
    let time = field("time");
    let time = time.get(5..19).unwrap_or(time).replace('T', " ");
    let mut line = format!("{time} {}", field("ev"));
    if !field("agent").is_empty() {
        line.push_str(&format!(" {}", field("agent")));
    }
    if !field("op").is_empty() {
        line.push_str(&format!(" {}", field("op")));
    }
    if let Some(ok) = row.get("ok").and_then(Value::as_bool) {
        line.push_str(if ok { " ✓" } else { " ✗" });
    }
    if let Value::Object(map) = row {
        for (key, value) in map {
            if matches!(key.as_str(), "at" | "time" | "ev" | "agent" | "op" | "ok") {
                continue;
            }
            let value = match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            line.push_str(&format!(" {key}={value}"));
        }
    }
    line
}
