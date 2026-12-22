//! `gsdv agent-status-hook`: the provider hook of every agent terminal. It reports what only a
//! hook knows: the CLI session (SessionStart) and the file a Claude tool wrote (PostToolUse).
//! What an agent is doing comes from its terminal ([`crate::program_status`]).
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::env;
use std::io::Read;

/// Read one hook payload from stdin and report it. Example: `{"hook_event_name":"SessionStart"}`
/// from m1's own hook (`--nmk`, given at its launch) -> m1's session; from the global hook inside
/// m1 -> a classic report that gsdv drops, because the sender descends from m1.
pub fn run_from_stdin() -> Result<()> {
    let nmk = env::args().nth(2).as_deref() == Some("--nmk");
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .context("failed to read hook stdin")?;
    run_with_input(&input, nmk)
}

/// Report one hook payload: an NMK agent's own hook (`nmk`) or the agent named by the
/// environment. Example: (`{"hook_event_name":"SessionStart","session_id":"s1"}`, false) in
/// plain Agent a1 -> a1 runs session s1; no `GSDV_AGENT_ID` -> nothing.
fn run_with_input(input: &str, nmk: bool) -> Result<()> {
    let payload = serde_json::from_str::<Value>(input).unwrap_or(Value::Null);
    let Ok(agent_id) = env::var("GSDV_AGENT_ID") else {
        return Ok(());
    };
    let agent_id = agent_id.trim();
    if agent_id.is_empty() {
        return Ok(());
    }
    // A CLI the Agent ran in its shell (`codex exec`, `claude -p`) inherits GSDV_AGENT_ID too;
    // its session is not the Agent's.
    let shell_thread = env::var(crate::terminal_launch::CODEX_THREAD_ID_ENV).unwrap_or_default();
    if nested_in_codex_shell(&shell_thread, &payload) {
        return Ok(());
    }
    let workspace_dir = env::var("GSDV_WORKSPACE_DIR").unwrap_or_default();
    let event = payload
        .get("hook_event_name")
        .and_then(Value::as_str)
        .unwrap_or("");
    match event {
        // gsdv finds the NMK agent by this process. The classic session receiver also
        // matches a workspace path, which would bind the node to the main Agent.
        "SessionStart" if nmk => return register_nmk_session(&payload),
        "SessionStart" => notify_agent_session(agent_id, &workspace_dir, &payload),
        "PostToolUse" if !nmk => {
            if let Some(path) = written_file(&payload) {
                notify_agent_file(agent_id, &workspace_dir, path);
            }
        }
        // Events an older gsdv registered, still sent by sessions started under it.
        _ => {}
    }
    Ok(())
}

/// Whether the reporting CLI was started from a Codex shell command rather than by gsdv: Codex
/// gives those commands its thread id in `CODEX_THREAD_ID`, gsdv blanks it for its Agents.
///
/// Example: "t-outer", session "t-inner" -> true; "", any -> false; "t1", session "t1" -> false.
fn nested_in_codex_shell(shell_thread: &str, payload: &Value) -> bool {
    let session = payload
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    !shell_thread.is_empty() && shell_thread != session
}

/// Whether a hook event comes from a sub-agent inside the session (a K inside its M): Claude
/// gives those `agent_id` / `agent_type`. Example: SessionStart with agent_id "a5d1…" -> true;
/// the main session's -> false.
fn from_subagent(payload: &Value) -> bool {
    ["agent_id", "agent_type"]
        .iter()
        .any(|key| payload.get(key).is_some_and(|value| !value.is_null()))
}

/// Bind the CLI session of an NMK agent, with Claude's inbox socket. Example: session "0199…" of
/// m1 -> RegisterSession; without an id, or a sub-agent's -> nothing.
fn register_nmk_session(payload: &Value) -> Result<()> {
    let Some(session_id) = payload["session_id"].as_str().filter(|id| !id.is_empty()) else {
        return Ok(());
    };
    if from_subagent(payload) {
        return Ok(());
    }
    let command = crate::nmk_cli::Command::RegisterSession {
        kind: env::var("GSDV_AGENT_KIND")?.parse()?,
        session_id: session_id.to_owned(),
        inbox: env::var_os("CLAUDE_CODE_MESSAGING_SOCKET").map(Into::into),
    };
    crate::nmk_socket::call(command, Default::default())?;
    Ok(())
}

/// The file a Claude write tool just wrote. Example: PostToolUse Write `/repo/a.md` ->
/// Some("/repo/a.md"); PostToolUse Bash -> None.
fn written_file(payload: &Value) -> Option<&str> {
    let input = payload.get("tool_input")?;
    ["file_path", "notebook_path"]
        .into_iter()
        .find_map(|key| input.get(key).and_then(Value::as_str))
}

/// Ask the running gsdv to check the file an agent wrote.
///
/// Example: `notify_agent_file("a1", "/repo", "/repo/a.md")` -> `agent.files` hook frame.
fn notify_agent_file(agent_id: &str, workspace_dir: &str, path: &str) {
    send(
        crate::hook::AGENT_FILES_KEY,
        &json!({ "agent_id": agent_id, "workspace": workspace_dir, "paths": [path] }),
    );
}

/// Send one frame to the running gsdv; without one it is lost. Example: ("agent.files", {…}).
fn send(key: &str, data: &Value) {
    let endpoint =
        env::var("GSDV_HOOK_ENDPOINT").unwrap_or_else(|_| crate::hook::app_hook_endpoint());
    let _ = crate::hook::send_hook_event_attributed(&endpoint, key, &data.to_string());
}

/// The Claude process running this hook and its parent: Claude gives its hooks its own pid in
/// `CLAUDE_PID`. The parent covers a `claude` wrapper script that did not `exec`.
/// gsdv's Agent is one of them; a Claude the Agent started has a shell in between.
///
/// Example: "4242" whose parent is 4100 -> [4242, 4100]; "" (Codex, older Claude) -> [].
fn claude_pids(claude_pid: &str) -> Vec<u32> {
    let Ok(pid) = claude_pid.trim().parse::<u32>() else {
        return Vec::new();
    };
    std::iter::once(pid)
        .chain(crate::process_ancestry::parent_pid(pid))
        .collect()
}

/// Tell the running gsdv which CLI session an Agent runs.
/// Example: ("a1", "/repo", {"session_id":"s1"}) -> one `agent.session` frame with "s1".
fn notify_agent_session(agent_id: &str, workspace_dir: &str, payload: &Value) {
    send(
        crate::hook::AGENT_SESSION_KEY,
        &json!({
            "agent_id": agent_id,
            "workspace": workspace_dir,
            "session_id": payload.get("session_id").and_then(Value::as_str).unwrap_or(""),
            // Lets gsdv drop reports from an older process of the same slot.
            "launch": env::var(crate::terminal_launch::AGENT_LAUNCH_ENV).unwrap_or_default(),
            // Lets gsdv tell its Claude from a `claude -p` that Claude ran in its shell.
            "agent_pids": claude_pids(&env::var(crate::terminal_launch::CLAUDE_PID_ENV).unwrap_or_default()),
        }),
    );
}

#[cfg(test)]
#[path = "agent_status_hook_test.rs"]
mod agent_status_hook_test;
