//! Bounded provider transcript reads for the K dispatch portrait.

use super::agent::AgentKind;
use super::nmk_profile::Usage;
use super::session_stream::locate_session_file;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Read the latest explicit usage and context window, e.g. Codex 293468/475000.
pub(crate) async fn latest(kind: AgentKind, session: &str) -> Option<Usage> {
    let path = locate_session_file(kind, session).await?;
    let mut file = tokio::fs::File::open(path).await.ok()?;
    let end = file.seek(std::io::SeekFrom::End(0)).await.ok()?;
    let start = end.saturating_sub(1024 * 1024);
    file.seek(std::io::SeekFrom::Start(start)).await.ok()?;
    let mut bytes = Vec::new();
    file.take(end - start).read_to_end(&mut bytes).await.ok()?;
    bytes
        .rsplit(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find_map(|event| usage(kind, &event))
}

/// Extract per-turn usage from the provider's matching record, with no inferred model limits.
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
                .or_else(|| message["context_window"].as_u64())?;
            (used, window)
        }
        _ => return None,
    };
    (window > 0).then_some(Usage { used, window })
}
