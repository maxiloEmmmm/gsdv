//! Bounded provider transcript reads: the shared tail reader and the K portrait's usage.

use super::agent::AgentKind;
use super::nmk_profile::Usage;
use super::session_stream::locate_session_file;
use serde_json::Value;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Bytes read from the end of a transcript for usage and prompt lookups.
pub const TAIL_BYTES: u64 = 1024 * 1024;

/// Context window of a Claude model; its transcript records usage but not the window.
/// Example: "claude-opus-5-5" -> 200k, "claude-opus-5-5[1m]" -> 1M.
const CLAUDE_WINDOW: u64 = 200_000;
/// Window of Claude models whose name carries the 1M-context suffix.
const CLAUDE_LONG_WINDOW: u64 = 1_000_000;

/// Read at most `limit` bytes from the end of a file; the first line may be partial.
/// Example: a 3 MB rollout with limit 1 MB -> its last 1 MB.
pub async fn tail(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut file = tokio::fs::File::open(path).await.ok()?;
    let end = file.seek(std::io::SeekFrom::End(0)).await.ok()?;
    let start = end.saturating_sub(limit);
    file.seek(std::io::SeekFrom::Start(start)).await.ok()?;
    let mut bytes = Vec::new();
    file.take(end - start).read_to_end(&mut bytes).await.ok()?;
    Some(bytes)
}

/// Read the latest explicit usage and context window, e.g. Codex 293468/475000.
pub async fn latest(kind: AgentKind, session: &str) -> Option<Usage> {
    let path = locate_session_file(kind, session).await?;
    let bytes = tail(&path, TAIL_BYTES).await?;
    bytes
        .rsplit(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find_map(|event| usage(kind, &event))
}

/// Extract per-turn usage from the provider's matching record. Codex reports its window;
/// Claude's comes from the model name, e.g. 61k used of a 200k Claude window.
fn usage(kind: AgentKind, event: &Value) -> Option<Usage> {
    let (used, window) = match kind {
        AgentKind::Codex
            if event["type"] == "event_msg" && event["payload"]["type"] == "token_count" =>
        {
            let info = &event["payload"]["info"];
            (
                info["last_token_usage"]["input_tokens"].as_u64()?,
                info["model_context_window"].as_u64()?,
            )
        }
        AgentKind::Claude if event["type"] == "assistant" => {
            let message = &event["message"];
            let usage = &message["usage"];
            let used = usage["input_tokens"]
                .as_u64()?
                .saturating_add(usage["cache_creation_input_tokens"].as_u64().unwrap_or(0))
                .saturating_add(usage["cache_read_input_tokens"].as_u64().unwrap_or(0));
            let window = usage["context_window"]
                .as_u64()
                .or_else(|| message["context_window"].as_u64())
                .unwrap_or_else(|| {
                    let model = message["model"].as_str().unwrap_or_default();
                    if model.ends_with("[1m]") {
                        CLAUDE_LONG_WINDOW
                    } else {
                        CLAUDE_WINDOW
                    }
                });
            (used, window)
        }
        _ => return None,
    };
    (window > 0).then_some(Usage { used, window })
}
