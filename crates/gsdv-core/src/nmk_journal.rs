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
    /// "provider":"codex","model_provider":"acme","cwd":"/w"}.
    Start,
    /// An agent process was stopped or exited, e.g. {"agent":"n1"}.
    Stop,
    /// An agent's process runs but its session did not register in time (没连上), e.g.
    /// {"agent":"m1","after_secs":60}.
    NotReady,
    /// An agent's CLI session was recorded, e.g. {"agent":"m1","kind":"codex",
    /// "session":"0199…","via":"hook"}.
    Session,
    /// An agent command and its outcome, e.g. {"agent":"m1:k13","op":"inbox","ok":false}.
    Cmd,
    /// One attempt to return or build a change's worktree, e.g. {"change":"c34","by":"m1:k13"}.
    WorktreePrepare,
    /// The attempt gave the worktree, e.g. {"change":"c34","path":"…","rebuilt":true}.
    WorktreeReady,
    /// The attempt failed; the change is held with the reason, e.g. {"change":"c34","error":"…"}.
    WorktreeFailed,
    /// A run of a delivery's tests (gate) or a landing changed state, e.g. {"change":"c34",
    /// "purpose":"gate","state":"running"} or {"verdict":"failed","case":"a1"}.
    Verify,
    /// A job for the test machines went on, e.g. {"job":"t12","change":"c34","k":"k13","state":"held",
    /// "place":"lab1"}; states: queued, held, ended (with the results), died, returned, withdrawn.
    Queue,
    /// A delivery was checked or merged into the trial worktree, e.g. {"change":"c34",
    /// "agent":"k13","outcome":"queued"}.
    Merge,
    /// A lane's trial worktree was rebuilt, e.g. {"lane":". · main","entries":["c34/k13"]}.
    Integration,
    /// A landing or check-off came to an outcome, e.g. {"change":"c34","outcome":"landed"}.
    Land,
    /// gsdv moved a target branch, e.g. {"change":"c34","old":"1b42…","new":"7c0d…"}.
    TrunkAdvance,
    /// A load found a target branch rewritten by the user (e.g. `git pull --rebase`) and mailed
    /// the open changes on it, e.g. {"repo":"","branch":"main","old":"1b42…","new":"7c0d…",
    /// "merge":["c34"],"delivered":["c35"]}.
    TrunkRewritten,
    /// A lane job failed, e.g. {"lane":". · main","error":"…"}.
    MergeFailed,
    /// A review round opened, e.g. {"change":"c34","round":1}.
    Review,
    /// A round went to its M to read the diff, e.g. {"change":"c34","round":1,"why":"…"}.
    ManagerReview,
    /// A round was decided, e.g. {"change":"c34","round":1,"by":"m1","accepted":false}.
    Verdict,
    /// An action of a change was held, e.g. {"change":"c34","action":"land","reason":"…"}.
    Block,
    /// A hold went away, e.g. {"change":"c34","action":"land"}.
    Unblock,
    /// A hold was continued by its M or by gsdv once its waits were done, e.g.
    /// {"change":"c34","by":"gsdv","why":"c7 landed"}.
    Continue,
    /// An M, a K or the user paused the workspace, e.g. {"by":"m1:k13","reason":"disk full"},
    /// {"by":"user","reason":"手动暂停"}.
    Halt,
    /// The user lifted the workspace pause (「确认恢复」), e.g. {"by":"user","reported_by":
    /// "m1:k13","reason":"disk full"}.
    Resume,
    /// The user began a document or left it alone, e.g. {"node":"shop#p1/t1","active":true,
    /// "by":"n3"}, or a change stopped with its document, e.g. {"change":"c1","active":false,
    /// "withdrawn":["d5"]}.
    Active,
    /// A row was taken off tab N of an NS or put back, e.g. {"ns":"main","node":"shop#p1/t1",
    /// "listed":false,"by":"user"} (by: "user" for the menu, else the agent that was told).
    Listed,
    /// Who does a joint acceptance and what it waits for, e.g. {"node":"web#p1/t1/a1",
    /// "waits":["api#p1/t1/b2"],"by":"n3"}; no waits: that step no longer does it (by "gsdv": what it
    /// waited for is gone from the documents).
    Joint,
    /// An NS was created, removed or brought back, or it or an agent got another name, e.g.
    /// {"renamed":"m1","name":"billing","by":"c-main"}, {"removed":"main","agents":["c-main"],…}.
    Ns,
    /// The user opened an agent with 待确认 items its session did not have, and it was given them,
    /// e.g. {"agent":"n3","questions":["d1","d4"],"origin":"web"} (origin desktop or web).
    Pending,
    /// The desktop's NMK center changed (only desktop actions and the stop of the shown process
    /// write it), e.g. {"agent":"c-main"}, {"doc":"shop#p1"}, {"revision":17} or {}
    /// when nothing shows.
    Center,
    /// gsdv's "看看 inbox" nudge to an M and how it went, e.g. {"agent":"m1","via":"queue",
    /// "ok":false,"error":"codex queue exited with 1: …"}.
    Nudge,
    /// An M ran turns that brought nothing in and did nothing new: marked 疑似空转 (its process
    /// keeps running), e.g. {"agent":"m1","turns":3}; {"agent":"m1","cleared":true} when it
    /// makes progress again.
    Spin,
    /// A read mail left the ledger, with its full text, e.g. {"agent":"m1","change":"c34",
    /// "seq":7,"kind":"landed","sent":1764633600123,"text":"…"}.
    Mail,
    /// Expired verification evidence was deleted, e.g. {"changes":["c12"]}.
    EvidenceSwept,
    /// gsdv took the workspace's NMK up: the first row of a run, e.g. {}.
    Open,
    /// gsdv let it go (quit, workspace closed): the last row of a run, e.g. {}.
    Close,
    /// A change, or a mark of an M, entered another phase of the overview, e.g. {"of":"c34",
    /// "phase":"dev","why":{"case":"重名"}}, {"of":"m1/behind","phase":"stuck","why":{"mark":
    /// "目标分支落后远端：…"}}; `phase` null: it is over. `since` is the ledger's own time of a
    /// phase first seen later.
    Phase,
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
            Self::WorktreePrepare => "worktree_prepare",
            Self::WorktreeReady => "worktree_ready",
            Self::WorktreeFailed => "worktree_failed",
            Self::Verify => "verify",
            Self::Queue => "queue",
            Self::Merge => "merge",
            Self::Integration => "integration",
            Self::Land => "land",
            Self::TrunkAdvance => "trunk_advance",
            Self::TrunkRewritten => "trunk_rewritten",
            Self::MergeFailed => "merge_failed",
            Self::Review => "review",
            Self::ManagerReview => "manager_review",
            Self::Verdict => "verdict",
            Self::Block => "block",
            Self::Unblock => "unblock",
            Self::Continue => "continue",
            Self::Halt => "halt",
            Self::Resume => "resume",
            Self::Active => "active",
            Self::Listed => "listed",
            Self::Joint => "joint",
            Self::Ns => "ns",
            Self::Pending => "pending",
            Self::Center => "center",
            Self::Nudge => "nudge",
            Self::Spin => "spin",
            Self::Mail => "mail",
            Self::EvidenceSwept => "evidence_swept",
            Self::Open => "open",
            Self::Close => "close",
            Self::Phase => "phase",
        }
    }
}

/// Longest string kept per field of every row but a mail's, e.g. a result body is cut to 240
/// chars.
const FIELD_CHARS: usize = 240;

/// Append one event for `workspace`, e.g. (Cmd, {"agent":"m1:k13","op":"inbox"})
/// -> `{"at":1764633600123,"time":"2025-12-02T08:00:00.123+08:00","ev":"cmd",…}`.
/// `at` (Unix ms) is for arithmetic; `time` is the same instant as gsdv.log writes it.
pub fn record(workspace: &Path, event: NmkEvent, fields: Value) {
    record_at(workspace, event, file_sink::now_ms(), fields);
}

/// [`record`] with the time the writer also keeps itself, e.g. a phase the overview drew from
/// 10:32 on.
pub fn record_at(workspace: &Path, event: NmkEvent, at: u64, fields: Value) {
    let Some(dir) = nmk_worktree::workspace_dir(workspace) else {
        return;
    };
    // A mail row is the only copy of the mail: never cut.
    let fields = match event {
        NmkEvent::Mail => fields,
        _ => shorten(fields),
    };
    let mut line = json!({"at": at, "time": file_sink::local_stamp(at), "ev": event.as_str()});
    if let (Some(line), Value::Object(fields)) = (line.as_object_mut(), fields) {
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
