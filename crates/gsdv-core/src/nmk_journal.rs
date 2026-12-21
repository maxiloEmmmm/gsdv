//! Timestamped NMK event journal, one JSON object per line in `<nmk dir>/events.jsonl`.
//!
//! The ledger keeps current state only; the journal keeps when things happened: agent starts,
//! stops and turns, sessions and commands. Writes go through [`file_sink`].
use super::{file_sink, nmk_worktree};
use serde_json::{Value, json};
use std::path::Path;

/// Kind of a journal row, written as its `ev` string, e.g. Start -> "start".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmkEvent {
    /// An agent began a turn, e.g. {"agent":"m1"}.
    Busy,
    /// An agent finished a turn, e.g. {"agent":"m1"}.
    Idle,
    /// An agent process was launched with the provider it runs on, e.g. {"agent":"n1",
    /// "provider":"codex","model_provider":"frank","cwd":"/w"}.
    Start,
    /// An agent process was stopped or exited, e.g. {"agent":"n1"}.
    Stop,
    /// An agent exited before its session registered, e.g. {"agent":"m1","exited":"exit 1"}.
    NotReady,
    /// An agent's CLI session was recorded, e.g. {"agent":"m1","kind":"codex",
    /// "session":"0199…","via":"hook"}.
    Session,
    /// An agent command and its outcome, e.g. {"agent":"m1:k13","op":"inbox","ok":false}.
    Cmd,
    /// gsdv's "看看 inbox" nudge to an M and how it went, e.g. {"agent":"m1","via":"queue",
    /// "ok":false,"error":"codex queue exited with 1: …"}.
    Nudge,
    /// An M ran turns that brought nothing in and did nothing new: marked 疑似空转 (its process
    /// keeps running), e.g. {"agent":"m1","turns":3}; {"agent":"m1","cleared":true} when it
    /// makes progress again.
    Spin,
}

impl NmkEvent {
    /// The `ev` value in events.jsonl, e.g. NotReady -> "not_ready".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Idle => "idle",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::NotReady => "not_ready",
            Self::Session => "session",
            Self::Cmd => "cmd",
            Self::Nudge => "nudge",
            Self::Spin => "spin",
        }
    }
}

/// Longest string kept per field, e.g. a result body is cut to 240 chars.
const FIELD_CHARS: usize = 240;

/// Append one event for `workspace`, e.g. (Cmd, {"agent":"m1:k13","op":"inbox"})
/// -> `{"at":1764633600123,"time":"2025-12-02T08:00:00.123+08:00","ev":"cmd",…}`.
/// `at` (Unix ms) is for arithmetic; `time` is the same instant as gsdv.log writes it.
pub fn record(workspace: &Path, event: NmkEvent, fields: Value) {
    let Some(dir) = nmk_worktree::workspace_dir(workspace) else {
        return;
    };
    let at = file_sink::now_ms();
    let mut line = json!({"at": at, "time": file_sink::local_stamp(at), "ev": event.as_str()});
    if let (Some(line), Value::Object(fields)) = (line.as_object_mut(), shorten(fields)) {
        line.extend(fields);
    }
    file_sink::append(&dir.join("events.jsonl"), line.to_string());
}

/// Cut long strings so the journal stays small, e.g. a 4 KB result -> 240 chars + "…".
pub fn shorten(value: Value) -> Value {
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
