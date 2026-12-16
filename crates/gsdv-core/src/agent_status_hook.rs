use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::env;
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookStatus {
    Idle,
    Busy,
    Error,
}

pub fn run_from_stdin() -> Result<()> {
    // A managed NMK terminal supplies its own hook at process launch. Global hook
    // entries continue serving classic terminals and should not register this node twice.
    if env::var_os("GSDV_NMK_MANAGED_HOOK").is_some()
        && env::args().nth(2).as_deref() != Some("--nmk")
    {
        return Ok(());
    }
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .context("failed to read hook stdin")?;
    run_with_input(&input)
}

fn run_with_input(input: &str) -> Result<()> {
    let payload = serde_json::from_str::<Value>(input).unwrap_or(Value::Null);
    let Ok(agent_id) = env::var("GSDV_AGENT_ID") else {
        return Ok(());
    };
    let agent_id = agent_id.trim();
    if agent_id.is_empty() {
        return Ok(());
    }
    // A CLI the Agent ran in its shell (`codex exec`, `claude -p`) inherits GSDV_AGENT_ID too;
    // its session and turns are not the Agent's.
    let shell_thread = env::var(crate::terminal_launch::CODEX_THREAD_ID_ENV).unwrap_or_default();
    if nested_in_codex_shell(&shell_thread, &payload) {
        return Ok(());
    }
    let workspace_dir = env::var("GSDV_WORKSPACE_DIR").unwrap_or_default();
    let event = payload
        .get("hook_event_name")
        .and_then(Value::as_str)
        .unwrap_or("");
    // NMK has its own authenticated identity. The classic status receiver also
    // matches a workspace path, which would bind the node to the main Agent.
    if env::var_os(crate::nmk_socket::TOKEN_ENV).is_some() {
        return notify_nmk_activity(event, &payload);
    }
    if let Some(paths) = changed_files(event, &payload) {
        notify_agent_files(&workspace_dir, &paths);
    }
    let status = match event {
        "SessionStart" | "Stop" | "SessionEnd" => HookStatus::Idle,
        "UserPromptSubmit" | "PreModelRequest" => HookStatus::Busy,
        "PostModelRequest" if payload.get("status").and_then(Value::as_str) == Some("failed") => {
            HookStatus::Error
        }
        // A successful model request can still be followed by tool calls or another request.
        // Stop remains the only turn-level idle signal, preventing premature reordering.
        "PostModelRequest" => return Ok(()),
        _ => return Ok(()),
    };
    notify_agent_status(agent_id, &workspace_dir, status, &payload);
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

/// Bind a Claude session or forward turn activity. Example: Stop -> busy=false.
fn notify_nmk_activity(event: &str, payload: &Value) -> Result<()> {
    use crate::nmk_socket::{Command, call};
    let command = match event {
        "SessionStart" => {
            let Some(session_id) = payload["session_id"].as_str().filter(|id| !id.is_empty())
            else {
                return Ok(());
            };
            Command::RegisterSession {
                kind: env::var("GSDV_AGENT_KIND")?.parse()?,
                session_id: session_id.to_owned(),
                inbox: env::var_os("CLAUDE_CODE_MESSAGING_SOCKET").map(Into::into),
            }
        }
        "UserPromptSubmit" => Command::ClaudePrompt {
            session_id: payload["session_id"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            prompt: payload["prompt"].as_str().unwrap_or_default().to_owned(),
        },
        "PreToolUse" => Command::ClaudeActivity { busy: true },
        "Stop" | "SessionEnd" => Command::ClaudeActivity { busy: false },
        _ => return Ok(()),
    };
    call(command, None)?;
    Ok(())
}

/// Files an event asks gsdv to check: a Claude write names its file, a turn end names none.
///
/// Example: `PostToolUse` Write `/repo/a.md` -> `Some(["/repo/a.md"])`; `Stop` -> `Some([])`;
/// `UserPromptSubmit` -> `None`.
fn changed_files(event: &str, payload: &Value) -> Option<Vec<String>> {
    match event {
        // Codex 没有逐文件 hook：一轮结束时让 gsdv 对可见文件 stat 一次。
        "Stop" => Some(Vec::new()),
        "PostToolUse" => {
            let input = payload.get("tool_input")?;
            let path = ["file_path", "notebook_path"]
                .into_iter()
                .find_map(|key| input.get(key).and_then(Value::as_str))?;
            Some(vec![path.to_owned()])
        }
        _ => None,
    }
}

/// Ask the running gsdv to check the files an agent touched.
///
/// Example: `notify_agent_files("/repo", ["/repo/a.md"])` -> `agent.files` hook frame.
fn notify_agent_files(workspace_dir: &str, paths: &[String]) {
    let data = json!({ "workspace": workspace_dir, "paths": paths });
    let endpoint =
        env::var("GSDV_HOOK_ENDPOINT").unwrap_or_else(|_| crate::hook::app_hook_endpoint());
    let _ =
        crate::hook::send_hook_event(&endpoint, crate::hook::AGENT_FILES_KEY, &data.to_string());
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
        .chain(crate::process_parent::parent_pid(pid))
        .collect()
}

/// 通过 app hook socket/pipe 直接通知 GUI 状态变化。
fn notify_agent_status(agent_id: &str, workspace_dir: &str, status: HookStatus, payload: &Value) {
    let status = match status {
        HookStatus::Idle => "idle",
        HookStatus::Busy => "busy",
        HookStatus::Error => "error",
    };
    let mut data = json!({
        "agent_id": agent_id,
        "workspace": workspace_dir,
        "status": status,
        "session_id": payload.get("session_id").and_then(Value::as_str).unwrap_or(""),
        // Lets gsdv drop reports from an older process of the same slot.
        "launch": env::var(crate::terminal_launch::AGENT_LAUNCH_ENV).unwrap_or_default(),
        // Lets gsdv tell its Claude from a `claude -p` that Claude ran in its shell.
        "agent_pids": claude_pids(&env::var(crate::terminal_launch::CLAUDE_PID_ENV).unwrap_or_default()),
    });
    // Claude's user message of a new turn: the plain agent's `ok` check reads it (2.11).
    if payload.get("hook_event_name").and_then(Value::as_str) == Some("UserPromptSubmit")
        && let Some(prompt) = payload.get("prompt").and_then(Value::as_str)
    {
        data["prompt"] = json!(prompt);
    }
    let endpoint =
        env::var("GSDV_HOOK_ENDPOINT").unwrap_or_else(|_| crate::hook::app_hook_endpoint());
    let _ =
        crate::hook::send_hook_event(&endpoint, crate::hook::AGENT_STATUS_KEY, &data.to_string());
}

#[cfg(test)]
#[path = "agent_status_hook_test.rs"]
mod agent_status_hook_test;
