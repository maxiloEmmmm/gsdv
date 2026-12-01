//! Timestamped NMK event journal, one JSON object per line in `<nmk dir>/events.jsonl`.
//!
//! The ledger keeps current state only; the journal keeps when things happened, enough
//! to compute delivery latency (mail -> digest -> delivered), dispatch latency
//! (submit -> dispatch -> start) and K busy/idle time. Writes go through [`file_sink`].
use super::{file_sink, nmk_worktree};
use serde_json::{Value, json};
use std::path::Path;

/// Longest string kept per field, e.g. a result body is cut to 240 chars.
const FIELD_CHARS: usize = 240;

/// Append one event for `workspace`, e.g. ("dispatch", {"agent":"k2","change":"c4"})
/// -> `{"at":1764633600123,"ev":"dispatch","agent":"k2","change":"c4"}`.
pub(crate) fn record(workspace: &Path, event: &str, fields: Value) {
    let Some(dir) = nmk_worktree::workspace_dir(workspace) else {
        return;
    };
    let mut line = json!({"at": file_sink::now_ms(), "ev": event});
    if let (Some(line), Value::Object(fields)) = (line.as_object_mut(), shorten(fields)) {
        line.extend(fields);
    }
    file_sink::append(&dir.join("events.jsonl"), line.to_string());
}

/// Cut long strings so the journal stays small, e.g. a 4 KB result -> 240 chars + "…".
pub(crate) fn shorten(value: Value) -> Value {
    match value {
        Value::String(text) if text.chars().count() > FIELD_CHARS => {
            Value::String(text.chars().take(FIELD_CHARS).chain(['…']).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(shorten).collect()),
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, shorten(v))).collect())
        }
        other => other,
    }
}
