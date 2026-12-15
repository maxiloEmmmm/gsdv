//! Turn facts from a Codex rollout (the provider's own record), read once at the moment gsdv
//! needs them: how the turn that just ended finished (O-21 / O-26), and which prompts the user
//! typed after a given time (O-22 / O-24). Terminal titles and hooks only say busy / idle; the
//! rollout says whether a turn failed and what the user actually sent.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::agent::AgentKind;

/// First characters of every gsdv envelope (digests, recoveries), never a typed prompt.
const ENVELOPE_START: &str = "[NMK ";
/// Error texts that mean the provider is overloaded or rate limited (retry later), compared
/// case-insensitively, e.g. "exceeded retry limit, last status: 429 Too Many Requests".
const BUSY_MARKERS: [&str; 7] = [
    "429",
    "too many requests",
    "overloaded",
    "concurrency limit",
    "rate limit",
    "usage limit",
    "try again",
];
/// Error texts that mean the request itself is refused (a configuration error, O-63): a retry
/// gets the same answer, so gsdv does not retry. Compared case-insensitively, e.g. "The
/// 'gpt-6.3' model is not supported when using Codex with a ChatGPT account."
const REJECTED_MARKERS: [&str; 6] = [
    "model is not supported",
    "model_not_found",
    "model not found",
    "does not exist or you do not have access",
    "unsupported model",
    "invalid model",
];
/// Reads of a rollout that does not show the awaited record yet (the provider flushes it a
/// moment after the terminal title changes), and the pause between them.
const READS: u32 = 10;
/// Pause between two reads of the same rollout.
const READ_PAUSE: Duration = Duration::from_millis(200);

/// Rollout paths found so far by session ID: locating one walks the sessions tree.
static ROLLOUTS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

/// How a Codex turn ended, from its `task_complete` / `turn_aborted` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEnd {
    /// Finished normally.
    Completed,
    /// The user interrupted it (Esc).
    Aborted,
    /// The provider failed it (429, overload, account limit, dropped stream, unsupported model).
    Failed {
        /// The provider's error message.
        message: String,
        /// What the user typed into this turn, oldest first (gsdv envelopes left out); the
        /// failure means the provider did not act on it, e.g. ["加一个优先级字段"].
        typed: Vec<String>,
    },
}

/// What kind of provider failure a message describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Overloaded, rate or concurrency limited: wait and retry.
    Busy,
    /// Anything else that ended the turn with an error (stream disconnected, server error):
    /// temporary, retried like Busy.
    Interrupted,
    /// The request is refused as configured (unsupported or unknown model, O-63): retrying
    /// gets the same answer; the node is not ready until the user changes its settings.
    Rejected,
}

impl Failure {
    /// Classify a failure message. Example: "Concurrency limit exceeded for account" -> Busy;
    /// "The 'gpt-6.3' model is not supported when using Codex with a ChatGPT account." -> Rejected.
    pub fn of(message: &str) -> Self {
        let lower = message.to_lowercase();
        if REJECTED_MARKERS.iter().any(|marker| lower.contains(marker)) {
            Self::Rejected
        } else if BUSY_MARKERS.iter().any(|marker| lower.contains(marker)) {
            Self::Busy
        } else {
            Self::Interrupted
        }
    }

    /// Whether waiting and sending the same turn again can help. Example: Busy -> true;
    /// Rejected -> false.
    pub fn retried(self) -> bool {
        match self {
            Self::Busy | Self::Interrupted => true,
            Self::Rejected => false,
        }
    }

    /// The label shown on the node. Example: Busy -> "provider 繁忙".
    pub fn label(self) -> &'static str {
        match self {
            Self::Busy => "provider 繁忙",
            Self::Interrupted => "provider 轮次失败",
            Self::Rejected => "模型不可用",
        }
    }
}

/// Path of a Codex session's rollout, located once and cached. Example: thread UUID -> its jsonl.
async fn rollout(session: &str) -> Option<PathBuf> {
    if let Some(path) = ROLLOUTS
        .lock()
        .ok()
        .and_then(|cache| cache.as_ref()?.get(session).cloned())
    {
        return Some(path);
    }
    let path = crate::session_stream::locate_session_file(AgentKind::Codex, session).await?;
    if let Ok(mut cache) = ROLLOUTS.lock() {
        cache
            .get_or_insert_with(HashMap::new)
            .insert(session.to_owned(), path.clone());
    }
    Some(path)
}

/// Records of the rollout's tail at or after `after`, oldest first. Example: -> [task_started, …].
async fn records_since(session: &str, after: DateTime<Utc>) -> Vec<Value> {
    let Some(path) = rollout(session).await else {
        return Vec::new();
    };
    let Some(bytes) = crate::nmk_usage::tail(&path, crate::nmk_usage::TAIL_BYTES).await else {
        return Vec::new();
    };
    // The byte window may start inside a record; invalid lines are skipped one by one.
    bytes
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .filter(|record| record["type"] == "event_msg")
        .filter(|record| {
            record["timestamp"]
                .as_str()
                .and_then(|time| DateTime::parse_from_rfc3339(time).ok())
                .is_some_and(|time| time >= after)
        })
        .collect()
}

/// The typed text of a user-message record, e.g. `user_message` "ok" -> Some("ok"); None for
/// other records and for prompts that are not a single text item.
fn user_prompt(record: &Value) -> Option<String> {
    let payload = &record["payload"];
    match payload["type"].as_str()? {
        "user_message" => payload["message"].as_str().map(str::to_owned),
        "item_completed" if payload["item"]["type"] == "UserMessage" => {
            let [input] = payload["item"]["content"].as_array()?.as_slice() else {
                return None;
            };
            (input["type"] == "text")
                .then(|| input["text"].as_str().map(str::to_owned))
                .flatten()
        }
        _ => None,
    }
}

/// Prompts the user typed after `after`, oldest first, without gsdv envelopes; read once and
/// re-read briefly while nothing shows up. Example: "提交开发吧" steered into a digest turn ->
/// ["提交开发吧"].
pub async fn prompts_since(session: &str, after: DateTime<Utc>) -> Vec<String> {
    for read in 0..READS {
        let prompts: Vec<String> = records_since(session, after)
            .await
            .iter()
            .filter_map(user_prompt)
            .filter(|text| !text.starts_with(ENVELOPE_START))
            .collect();
        if !prompts.is_empty() || read + 1 == READS {
            return prompts;
        }
        tokio::time::sleep(READ_PAUSE).await;
    }
    Vec::new()
}

/// How the latest turn that ended at or after `after` finished, with the time of its end
/// record; None when the rollout shows no ended turn there (the title flapped, or the session
/// is not a Codex rollout). A failed turn carries what the user typed into it, which the
/// provider did not act on (O-63): the prompts after that turn's `task_started` (after
/// `after` when the window has none), so earlier turns' prompts are not counted.
/// Example: task_complete at 10:03:12.5 with error "429 Too Many Requests"
/// -> Some((Failed{"…429…", []}, 10:03:12.5)).
pub async fn turn_end(session: &str, after: DateTime<Utc>) -> Option<(TurnEnd, DateTime<Utc>)> {
    for read in 0..READS {
        let records = records_since(session, after).await;
        let end = records
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, record)| {
                let payload = &record["payload"];
                let at = record["timestamp"]
                    .as_str()
                    .and_then(|time| DateTime::parse_from_rfc3339(time).ok())?
                    .with_timezone(&Utc);
                let message = match payload["type"].as_str()? {
                    "turn_aborted" => return Some((TurnEnd::Aborted, at)),
                    "task_complete" => match payload["error"]["message"].as_str() {
                        Some(message) => message.to_owned(),
                        None if !payload["error"].is_null() => payload["error"].to_string(),
                        None => return Some((TurnEnd::Completed, at)),
                    },
                    _ => return None,
                };
                let start = records[..index]
                    .iter()
                    .rposition(|record| record["payload"]["type"] == "task_started")
                    .unwrap_or(0);
                let typed = records[start..index]
                    .iter()
                    .filter_map(user_prompt)
                    .filter(|text| !text.starts_with(ENVELOPE_START))
                    .collect();
                Some((TurnEnd::Failed { message, typed }, at))
            });
        if end.is_some() || read + 1 == READS {
            return end;
        }
        tokio::time::sleep(READ_PAUSE).await;
    }
    None
}
