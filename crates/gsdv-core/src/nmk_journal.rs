//! Timestamped NMK event journal, one JSON object per line in `<nmk dir>/events.jsonl`.
//!
//! The ledger keeps current state only; the journal keeps when things happened, enough
//! to compute delivery latency (mail -> digest -> delivered), dispatch latency
//! (submit -> dispatch -> start) and K busy/idle time. Writes go through [`file_sink`].
use super::{file_sink, nmk_worktree};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Kind of a journal row, written as its `ev` string, e.g. Start -> "start".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmkEvent {
    /// An N asked the user a question (`ask-user`), e.g. {"agent","decision":"d7","question","detail":true}.
    AskUser,
    /// gsdv accepted a delivery whose cases all have passing evidence, e.g. {"change":"c4","round":1}.
    AutoAccept,
    /// The user opened a row of the document change feed, e.g. {"id":17,"commit":"3f2a…"}.
    DocChangeRead,
    /// Drafts of an older ledger were dropped and their N told once, e.g. {"agent":"n-a","drafts":2}.
    DraftsDropped,
    /// An older ledger's Suite run was taken off the ledger with its next step, e.g.
    /// {"change":"c8","agent":"k9","plan":4,"purpose":"gate","next":"redeliver"}.
    SuiteDropped,
    /// A plain agent's `ok` check: the provider's user message after the user's Enter.
    SpecOk,
    /// One N turn completed a shared checkout audit.
    Audit,
    /// An event entered an agent's mailbox.
    Mail,
    /// A batch was merged into one digest and handed to the provider.
    Digest,
    /// The provider accepted a digest.
    Delivered,
    /// The provider refused a digest.
    DeliveryFailed,
    /// An agent started a turn.
    Busy,
    /// An agent finished a turn.
    Idle,
    /// An agent process was launched (with the provider it runs on).
    Start,
    /// An agent process was stopped.
    Stop,
    /// An agent command and its result (read commands excluded).
    Cmd,
    /// A K worktree is being created or switched.
    WorktreePrepare,
    /// A K worktree is ready (with the seeding report).
    WorktreeReady,
    /// A K waits for a worktree slot.
    WorktreeQueued,
    /// M's dispatch waits for a K: every K of its M busy, the worktree cap reached.
    DispatchQueued,
    /// A waiting dispatch was dropped: its change was amended, cancelled or accepted meanwhile.
    DispatchDropped,
    /// A change others wait on moved off a busy K's queue to a free or new K.
    BlockerMoved,
    /// A K worktree and TMPDIR were deleted.
    WorktreeRemoved,
    /// Preparing a K worktree failed, or (with "kept": true) its removal kept the folder because
    /// the wip commit failed.
    WorktreeFailed,
    /// A ledger worktree entry failed its check and was dropped (its slot freed), e.g.
    /// {"agent":"k3","path":"/…/worktrees/k3","change":"c3","reason":"…No such file…",
    /// "missing":true,"breaker_cleared":true}.
    WorktreeGone,
    /// A K with open work gave its worktree to a K that needed a slot while it was held or idle
    /// (O-47), e.g. {"agent":"k1","change":"c21","waits":"c20","for":"k4","cause":"held",
    /// "idle_ms":91000}.
    WorktreeYield,
    /// A K result was checked: queued for the trial worktree, empty, conflict or refused.
    Merge,
    /// The trial worktree was rebuilt.
    Integration,
    /// A delivered branch stopped merging and went back to its K.
    Bounce,
    /// An accepted change joined the land queue.
    Landing,
    /// A landing finished: landed (squashed into the trunk) or conflict.
    Land,
    /// A lane job (landing, trial rebuild) failed.
    MergeFailed,
    /// An idle K was parked.
    Park,
    /// The repeat breaker stopped an agent, e.g. {"agent":"m1","reason":"…","restart":true}.
    Breaker,
    /// The stalls changed: open work nothing moves, with each cause, e.g. {"stalls":[{"agent":"m1",
    /// "cause":"breaker",…}]}; an empty list when work moves again.
    Stall,
    /// Leftover processes of an agent were stopped.
    Reaped,
    /// The workspace paused.
    Pause,
    /// The user resumed the workspace.
    Resume,
    /// A resumed session runs on another provider than configured.
    SessionProvider,
    /// A launched node did not connect within the connect check (likely held by a dialog).
    NotReady,
    /// Prerequisites completed; M was told which waiting parts it may dispatch now.
    Released,
    /// The trunk moved to a new commit (squash of a change), with old and new heads.
    TrunkAdvance,
    /// A spec load found the branch rewritten by the user (`git pull --rebase`, reset): the head
    /// gsdv saw before is no longer on it (O-66), e.g. {"repo","branch","old","new","told":["k2"]}.
    TrunkRewritten,
    /// A spec load found the branch's content outside `gsdv-spec/` changed under a trial
    /// worktree built on the old head (O-64): the Ns of the deliveries waiting there were told to
    /// have them tried again, e.g. {"repo","branch","old","new","rewritten":false,"told":[…]}.
    TrunkMoved,
    /// The target branches gsdv owns changed: set by an N, imported from lines left in older
    /// documents, or those lines removed, e.g. {"op":"import","repos":{"svc/a":"release/1.0"}}.
    Branch,
    /// A read-only fetch of a lane's remote (O-64): the new comparison, or a failure (shown to
    /// nobody), e.g. {"lane":"orbit-api · main","ok":true,"tracking":"origin/main","behind":1}.
    RemoteFetch,
    /// Questions withdrawn in the same batch were dropped with their withdrawal.
    Cancelled,
    /// A change's source N cancelled it (`cancel`): what was dropped and released, e.g.
    /// {"change":"c22","by":"n-…","reason":"…","working":["k3"],"withdrawn":["d5"],"released":[…]}.
    ChangeCancelled,
    /// gsdv re-dispatched a change to its K by itself (after a return or a delivery it
    /// withdrew, O-67), e.g. {"agent":"k3","change":"c37","plan":1,"by":"gsdv","manager":"m1"}.
    Redispatch,
    /// A change's action became held, or its reason changed (change, action, reason, new).
    Block,
    /// A held action went through and its block item is gone.
    Unblock,
    /// An N continued a held action on its change; the action is redone once.
    Continue,
    /// A gate or landing `--cmd` run was queued or finished (change, purpose, verdict), e.g.
    /// {"change":"c12","purpose":"gate","verdict":"failed","case":"55b0"}.
    Verify,
    /// The environment object changed: a deploy recorded, a use asked for, granted or
    /// released, a machine checked, e.g. {"op":"set","machine":"lab1","component":"svc",
    /// "commit":"9eba316…","by":"k1"}.
    Env,
    /// A delivered round went to its M to read the diff before it merges (only tests changed,
    /// or a `--note` case), e.g. {"change":"c25","round":1,"manager":"m1","why":"…"}.
    ManagerReview,
    /// A repo, project or task N told its running descendant Ns about a document change.
    Notify,
    /// M told another step's N about a defect found while working on one of its changes.
    Report,
    /// An N asked the N of another document to change it (`request`, O-14).
    Request,
    /// gsdv continued a hold once by itself after the event it waited for (O-16 / O-25).
    AutoContinue,
    /// One target of a hold that waits for several was done; the hold stays with the rest
    /// (change, block, done, left).
    WaitDone,
    /// A provider failed an agent's turn; its messages are re-delivered after a backoff (O-21).
    ProviderRetry,
    /// A provider failed an N's own turn (nothing of gsdv's in it): nothing is re-sent, the
    /// node shows the reason and what the user typed (O-63).
    ProviderFailed,
    /// The provider's record was read for a plain agent's `ok` (O-22 / O-24).
    TurnCheck,
    /// An N's `spec` command committed a requirement change to the trunk.
    Spec,
    /// That `spec` change altered a ticked step's cases and unticked it.
    SpecUntick,
    /// The workspace N handed a node over to its N (target, delivered now or on its start).
    Handoff,
    /// A K's turn ended without any protocol command while it held an undelivered
    /// assignment; its M was told (O-29), e.g. {"agent":"k2","change":"c7"}.
    Undelivered,
    /// A resumed session was started under other role rules and got the current ones (O-31).
    RulesUpdated,
    /// The user started a step: its N got a one-time development submit permission (O-46),
    /// e.g. {"step":"n-…-3231bf","by":"n-…-ner8"}.
    SubmitGrant,
    /// A step's development submit used its permission up, e.g. {"step", "change":"c24", "by"}.
    SubmitGrantUsed,
    /// A permission went without a submit: the user stopped that N, or the step was ticked or
    /// removed, e.g. {"step", "by", "why":"stopped by the user"}.
    SubmitGrantRevoked,
    /// An N's prepare start: `started` (gsdv started it for unread items in its inbox),
    /// `failed` (an N's start failed before a process ran: launch refused or PTY not opened;
    /// not retried until the user opens it, `error`) or `opened` (the user opened an N process
    /// for the first time; `read`: gsdv had handed it a digest before, i.e. it was prepared),
    /// e.g. {"agent":"n-…-ab12","state":"started"}.
    Prepare,
    /// gsdv gave a change to the M of its intent: at its submit, or on the spec load that gave
    /// a change held for its intent one, e.g. {"change":"c7","intent":"dark-mode","manager":"m2",
    /// "by":"submit"} / {"change":"c8",…,"by":"load"}.
    Route,
    /// The first change of an intent line created its M, e.g. {"manager":"m2",
    /// "intent":"dark-mode","change":"c7"}.
    ManagerCreated,
    /// A change of an older ledger got its intent from its node and keeps its M, e.g.
    /// {"change":"c3","intent":"export-csv","manager":"m1"}.
    IntentSeeded,
}

impl NmkEvent {
    /// The `ev` value in events.jsonl, e.g. WorktreeReady -> "worktree_ready".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AskUser => "ask_user",
            Self::AutoAccept => "auto_accept",
            Self::DocChangeRead => "doc_change_read",
            Self::DraftsDropped => "drafts_dropped",
            Self::SuiteDropped => "suite_dropped",
            Self::SpecOk => "spec_ok",
            Self::Audit => "audit",
            Self::Mail => "mail",
            Self::Digest => "digest",
            Self::Delivered => "delivered",
            Self::DeliveryFailed => "delivery_failed",
            Self::Busy => "busy",
            Self::Idle => "idle",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::NotReady => "not_ready",
            Self::Released => "released",
            Self::Cmd => "cmd",
            Self::WorktreePrepare => "worktree_prepare",
            Self::WorktreeReady => "worktree_ready",
            Self::WorktreeQueued => "worktree_queued",
            Self::DispatchQueued => "dispatch_queued",
            Self::DispatchDropped => "dispatch_dropped",
            Self::BlockerMoved => "blocker_moved",
            Self::WorktreeRemoved => "worktree_removed",
            Self::WorktreeFailed => "worktree_failed",
            Self::WorktreeGone => "worktree_gone",
            Self::WorktreeYield => "worktree_yield",
            Self::Merge => "merge",
            Self::Integration => "integration",
            Self::Bounce => "bounce",
            Self::Landing => "landing",
            Self::Land => "land",
            Self::MergeFailed => "merge_failed",
            Self::Park => "park",
            Self::Breaker => "breaker",
            Self::Stall => "stall",
            Self::Reaped => "reaped",
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::SessionProvider => "session_provider",
            Self::TrunkAdvance => "trunk_advance",
            Self::TrunkRewritten => "trunk_rewritten",
            Self::TrunkMoved => "trunk_moved",
            Self::Branch => "branch",
            Self::RemoteFetch => "remote_fetch",
            Self::Cancelled => "cancelled",
            Self::ChangeCancelled => "change_cancelled",
            Self::Redispatch => "redispatch",
            Self::Block => "block",
            Self::Unblock => "unblock",
            Self::Continue => "continue",
            Self::Verify => "verify",
            Self::Env => "env",
            Self::ManagerReview => "manager_review",
            Self::Notify => "notify",
            Self::Report => "report",
            Self::Request => "request",
            Self::AutoContinue => "auto_continue",
            Self::WaitDone => "wait_done",
            Self::ProviderRetry => "provider_retry",
            Self::ProviderFailed => "provider_failed",
            Self::TurnCheck => "turn_check",
            Self::Spec => "spec",
            Self::SpecUntick => "spec_untick",
            Self::Handoff => "handoff",
            Self::Undelivered => "undelivered",
            Self::RulesUpdated => "rules_updated",
            Self::SubmitGrant => "submit_grant",
            Self::SubmitGrantUsed => "submit_grant_used",
            Self::SubmitGrantRevoked => "submit_grant_revoked",
            Self::Prepare => "prepare",
            Self::Route => "route",
            Self::ManagerCreated => "manager_created",
            Self::IntentSeeded => "intent_seeded",
        }
    }
}

/// `reason` of a `stop` row: an M with no open change idled past the park limit; its session
/// is kept and its next mail starts it again.
pub const STOP_NO_OPEN_CHANGE: &str = "no open change";

/// `reason` of a `stop` row: an N gsdv started to prepare, never opened by the user, idled past
/// the park limit with an empty mailbox; its session is kept and its next inbox item prepares
/// it again.
pub const STOP_IDLE: &str = "idle";

/// `reason` of a `stop` row: a settings change restarted the agent, the row's `scope` says
/// which: `workspace` (a save of the NMK settings stops every running agent, O-63) or `node`
/// (its own Set model / provider / CLI, O-70).
pub const STOP_SETTINGS: &str = "settings";

/// Longest string kept per field, e.g. a result body is cut to 240 chars.
const FIELD_CHARS: usize = 240;

/// Rows recorded by this process, in any workspace; a view derived from the journal (the NMK
/// overview panel) compares it to notice new events without reading the file.
static REVISION: AtomicU64 = AtomicU64::new(0);

/// Number of rows recorded so far by this process. Example: after two `record` calls -> 2.
pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

/// Append one event for `workspace`, e.g. (Cmd, {"agent":"k2","change":"c4"})
/// -> `{"at":1764633600123,"time":"2025-12-02T08:00:00.123+08:00","ev":"dispatch",…}`.
/// `at` (Unix ms) is for arithmetic; `time` is the same instant as gsdv.log writes it.
pub fn record(workspace: &Path, event: NmkEvent, fields: Value) {
    let Some(dir) = nmk_worktree::workspace_dir(workspace) else {
        return;
    };
    REVISION.fetch_add(1, Ordering::Relaxed);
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
