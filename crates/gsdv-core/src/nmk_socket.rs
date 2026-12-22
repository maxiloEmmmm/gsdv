//! Agent RPC over the workspace's existing authenticated Unix hook socket: one framed
//! [`Request`] in, one JSON [`Reply`] line out. What the commands are is [`crate::nmk_cli`].

#[cfg(unix)]
use crate::hook;
use crate::nmk_cli::Command;
#[cfg(unix)]
use anyhow::Context;
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Framed hook key for one command and one JSON response line.
pub const KEY: &str = "nmk";
/// Rejection when no ancestor of the caller is an NMK agent of this gsdv, e.g. a plain agent
/// asked to hand work to NMK, or a daemon whose starting command has exited.
pub const NOT_NMK: &str = "这是 gsdv 启动的 NMK 专用命令：gsdv 按进程的父进程链认人，这条命令的上级里没有 NMK 角色的进程。普通 agent 把工作交给 NMK 请按 `\"${GSDV_BIN:-gsdv}\" spec --help` 的流程（spec add-step / spec submit）。NMK 角色请直接在自己的命令里跑，不要放进脱离出去的后台进程（setsid、tmux、父进程已退出的 nohup）";

/// The plain agent behind a `gsdv spec` write. Example: {workspace: "/w", agent_id: "a2",
/// token: "9c1e…"}.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlainAgent {
    /// Workspace root from its environment, e.g. "/w".
    pub workspace: PathBuf,
    /// Its agent id, e.g. "a2".
    pub agent_id: String,
    /// Its spec capability, never included in replies or logs.
    pub token: String,
}

/// One command. An NMK caller is not named here: gsdv finds it by the process that connected.
/// Example: m1's K k13 runs `gsdv nmk --as k13 inbox` in c34's worktree -> {plain: None, as_k:
/// Some("k13"), cwd: Some(<worktree>), codex_thread: Some(<k13's sub-thread>), command: Inbox}.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The plain agent of a `gsdv spec` write; None for every `gsdv nmk` command and hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<PlainAgent>,
    /// `--as kNN`: the K inside the calling M this command is from, e.g. Some("k13").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_k: Option<String>,
    /// The caller's working directory, e.g. a K's change worktree; a soft hint, never a
    /// reason to refuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// `CODEX_THREAD_ID` of the calling shell: the Codex thread that ran the command, e.g. a
    /// K's sub-thread inside M; None outside Codex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_thread: Option<String>,
    /// `CLAUDE_CODE_SESSION_ID` of the calling shell, e.g. Some("5d1c…"); None outside Claude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_session: Option<String>,
    /// `CLAUDE_CODE_MESSAGING_SOCKET` of the calling shell: that session's inbox socket, e.g.
    /// Some("/tmp/claude-…/inbox.sock").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_inbox: Option<PathBuf>,
    /// `--json`: reply with JSON instead of compact text (tests).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json: bool,
    /// The command and its parameters.
    pub command: Command,
}

/// The answer to the calling agent: Ok(text or JSON), Err(the reason), e.g. Ok("你是 m1 …").
pub type Reply = std::result::Result<Value, String>;

/// How a CLI call identifies itself beyond its process, e.g. `--as k13 --json`.
#[derive(Debug, Clone, Default)]
pub struct CallFlags {
    /// `--as kNN`, e.g. Some("k13").
    pub as_k: Option<String>,
    /// `--json`.
    pub json: bool,
}

/// A variable of the environment that may be missing, e.g. unset or empty -> None.
#[cfg(unix)]
fn optional(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// A variable of the agent environment. Example: "GSDV_AGENT_ID" -> Ok("a2"); unset or empty
/// -> Err("missing GSDV_AGENT_ID in agent environment").
#[cfg(unix)]
fn required(name: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .with_context(|| format!("missing {name} in agent environment"))
}

/// Send one NMK command; gsdv takes the caller from this process's ancestors. Example: outside
/// any gsdv terminal, or in a plain agent's -> Err([`NOT_NMK`]); a refused command -> Err with
/// the drain's reason.
#[cfg(unix)]
pub fn call(command: Command, flags: CallFlags) -> Result<Value> {
    let Ok(endpoint) = required("GSDV_HOOK_ENDPOINT") else {
        bail!("{NOT_NMK}");
    };
    send(&endpoint, None, command, flags)
}

/// Send a plain agent's spec write with the capability in its environment, e.g. `gsdv spec
/// submit` in a2 -> the reply; without `GSDV_SPEC_TOKEN` -> Err naming it.
#[cfg(unix)]
pub fn call_plain(command: Command) -> Result<Value> {
    let endpoint = required("GSDV_HOOK_ENDPOINT")?;
    let plain = PlainAgent {
        workspace: required("GSDV_WORKSPACE_DIR")?.into(),
        agent_id: required("GSDV_AGENT_ID")?,
        token: required(crate::workspace::nmk::SPEC_TOKEN_ENV)?,
    };
    send(&endpoint, Some(plain), command, CallFlags::default())
}

/// Send one request and wait for its reply; this process stays until then, so gsdv can look up
/// its ancestors. Example: (socket, None, Whoami, {}) in m1 -> Ok("你是 m1 …").
#[cfg(unix)]
fn send(
    endpoint: &str,
    plain: Option<PlainAgent>,
    command: Command,
    flags: CallFlags,
) -> Result<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let request = Request {
        plain,
        as_k: flags.as_k,
        cwd: std::env::current_dir().ok(),
        codex_thread: optional(crate::terminal_launch::CODEX_THREAD_ID_ENV),
        claude_session: optional("CLAUDE_CODE_SESSION_ID"),
        claude_inbox: optional("CLAUDE_CODE_MESSAGING_SOCKET").map(PathBuf::from),
        json: flags.json,
        command,
    };
    let frame = hook::encode_hook_frame(KEY, &serde_json::to_string(&request)?)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .context("connect to gsdv")?;
            stream.write_all(&frame).await.context("send command")?;
            let mut bytes = Vec::new();
            stream
                .read_to_end(&mut bytes)
                .await
                .context("read command reply")?;
            let reply: Reply = serde_json::from_slice(&bytes).context("invalid gsdv reply")?;
            reply.map_err(anyhow::Error::msg)
        })
}

/// Report the transport availability on other platforms, e.g. `help` still works on Windows.
#[cfg(not(unix))]
pub fn call(_: Command, _: CallFlags) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Non-Unix builds have no socket.
#[cfg(not(unix))]
pub fn call_plain(_: Command) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Decode a request and asynchronously write its drain-confirmed result back to the same Unix
/// connection; provider hook signals are acknowledged as soon as they are queued.
/// Example: ClaudeActivity -> `{"Ok":{}}` at once; whoami -> the drain's reply.
#[cfg(unix)]
pub async fn serve(
    mut stream: tokio::net::UnixStream,
    data: &str,
    enqueue: impl FnOnce(Request, tokio::sync::oneshot::Sender<Reply>) -> bool,
) {
    use tokio::io::AsyncWriteExt;
    let reply = match serde_json::from_str::<Request>(data) {
        Ok(request) => {
            // Provider hooks (session binding, turn activity) are one-way signals; the hook
            // process must not wait for the UI drain, which under load takes seconds.
            let signal = request.command.is_signal();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            if !enqueue(request, sender) {
                Err("gsdv event loop is closed".into())
            } else if signal {
                Ok(Value::Object(Default::default()))
            } else {
                receiver
                    .await
                    .unwrap_or_else(|_| Err("workspace closed before completion".into()))
            }
        }
        Err(error) => Err(format!("invalid NMK command: {error}")),
    };
    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes).await;
    }
}
