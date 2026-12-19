//! The last command each agent ran and its outcome, kept in the ledger: a gsdv restart ends
//! turns mid-way, and M's recovery summary lists where each agent of its intent lines stopped.
use crate::nmk_model::NmkRole;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most characters of one command field in a summary.
const FIELD_CHARS: usize = 40;
/// Most characters of a command summary.
const COMMAND_CHARS: usize = 120;
/// Most characters of a kept error line.
const ERROR_CHARS: usize = 200;

/// One agent's last command, e.g. n-i-x at 21:28 ran `branch branch=feat/x node=aria2`, refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkLastCommand {
    /// When it was answered, Unix milliseconds.
    pub at: u64,
    /// The command in short, e.g. "branch branch=feat/x node=aria2".
    pub command: String,
    /// The first line of its error; None when it succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl NmkLastCommand {
    /// Keep a command and its outcome.
    /// Example: ({"op":"branch","node":"aria2","branch":"feat/x"}, Err("aria2 里没有\n…"), t) ->
    /// {at: t, command: "branch branch=feat/x node=aria2", error: Some("aria2 里没有")}.
    pub fn of(command: &Value, result: &Result<Value, String>, at: u64) -> Self {
        Self {
            at,
            command: summary(command),
            error: result
                .as_ref()
                .err()
                .map(|error| cut(error.trim().lines().next().unwrap_or_default(), ERROR_CHARS)),
        }
    }

    /// The recovery summary line for `agent`; an N is named as one.
    /// Example: ("n-i-x", refused at 21:28) -> "N n-i-x 最后：21:28 branch branch=feat/x
    /// node=aria2 → 失败：aria2 里没有"; ("k1", ok) -> "k1 最后：21:27 result change_id=c2 → ok".
    pub fn line(&self, agent: &str) -> String {
        let role = if NmkRole::of(agent) == Some(NmkRole::N) {
            "N "
        } else {
            ""
        };
        let outcome = match &self.error {
            None => "ok".to_owned(),
            Some(error) => format!("失败：{error}"),
        };
        format!(
            "{role}{agent} 最后：{} {} → {outcome}",
            crate::nmk_doc_diff::clock(self.at),
            self.command
        )
    }
}

/// A command in short: its op, then each scalar field as `key=value` (lists, objects, empty and
/// false fields left out), cut to [`COMMAND_CHARS`].
/// Example: {"op":"result","change_id":"c2","plan":0,"text":"做完了","cases":[…]} ->
/// "result change_id=c2 plan=0 text=做完了".
fn summary(command: &Value) -> String {
    let Some(fields) = command.as_object() else {
        return String::new();
    };
    let mut words = vec![
        fields
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned(),
    ];
    for (key, value) in fields.iter().filter(|(key, _)| *key != "op") {
        let shown = match value {
            Value::String(text) if !text.trim().is_empty() => cut(text, FIELD_CHARS),
            Value::Number(number) => number.to_string(),
            Value::Bool(true) => "true".to_owned(),
            _ => continue,
        };
        words.push(format!("{key}={shown}"));
    }
    cut(&words.join(" "), COMMAND_CHARS)
}

/// `text` on one line (whitespace runs folded), at most `max` characters, "…" when cut.
/// Example: ("做完了\n  细节", 40) -> "做完了 细节"; ("abcdef", 3) -> "abc…".
fn cut(text: &str, max: usize) -> String {
    let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if folded.chars().count() <= max {
        return folded;
    }
    let mut out: String = folded.chars().take(max).collect();
    out.push('…');
    out
}
