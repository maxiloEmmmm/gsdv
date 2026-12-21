//! Agent RPC over the workspace's existing authenticated Unix hook socket: one framed
//! [`Request`] in, one JSON [`Reply`] line out. What the commands are is [`crate::nmk_cli`].

#[cfg(unix)]
use crate::hook;
use crate::nmk_cli::Command;
use anyhow::{Result, bail};
#[cfg(unix)]
use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Framed hook key for one command and one JSON response line.
pub const KEY: &str = "nmk";
/// Opaque capability set by the host for one running agent.
pub const TOKEN_ENV: &str = "GSDV_NMK_TOKEN";
/// Rejection when the caller has no NMK identity, e.g. a plain agent asked to hand work to NMK.
pub const NOT_NMK: &str = "这是 gsdv 启动的 NMK 专用命令，你不是 NMK 角色；普通 agent 把工作交给 NMK 请按 `\"${GSDV_BIN:-gsdv}\" spec --help` 的流程（spec add-step / spec submit），不要寻找 token";

/// One command bound to a workspace and an agent process. Example: m1's K k13 runs
/// `gsdv nmk --as k13 inbox` in c34's worktree -> {agent_id: "m1", as_k: Some("k13"), cwd:
/// Some(<worktree>), codex_thread: Some(<k13's sub-thread>), command: Inbox}.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Workspace root injected by the host, e.g. "/w".
    pub workspace: PathBuf,
    /// Workspace-local stable agent id, e.g. "m1".
    pub agent_id: String,
    /// Process capability checked by the event owner, never included in replies or logs.
    pub token: String,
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
    /// `--json`: reply with JSON instead of compact text (tests).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json: bool,
    /// The command and its parameters.
    pub command: Command,
}

/// The answer to the calling agent: Ok(text or JSON), Err(the reason), e.g. Ok("你是 m1 …").
pub type Reply = std::result::Result<Value, String>;

/// How a CLI call identifies itself beyond the injected environment, e.g. `--as k13 --json`.
#[derive(Debug, Clone, Default)]
pub struct CallFlags {
    /// `--as kNN`, e.g. Some("k13").
    pub as_k: Option<String>,
    /// `--json`.
    pub json: bool,
}

/// Send a single command with the host-injected NMK identity. Example: no GSDV_NMK_TOKEN ->
/// Err([`NOT_NMK`]); a refused command -> Err with the drain's reason.
#[cfg(unix)]
pub fn call(command: Command, flags: CallFlags) -> Result<Value> {
    // No NMK identity: point plain agents at `gsdv spec` instead of a missing token.
    if std::env::var_os(TOKEN_ENV).is_none_or(|token| token.is_empty()) {
        bail!("{NOT_NMK}");
    }
    call_with(TOKEN_ENV, command, flags)
}

/// Send one command with the capability in `token_env`, e.g. a plain agent's
/// `GSDV_SPEC_TOKEN` for `gsdv spec add-step`.
#[cfg(unix)]
pub fn call_with(token_env: &str, command: Command, flags: CallFlags) -> Result<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let required = |name| {
        std::env::var(name)
            .ok()
            .filter(|s| !s.is_empty())
            .with_context(|| format!("missing {name} in agent environment"))
    };
    let endpoint = required("GSDV_HOOK_ENDPOINT")?;
    let request = Request {
        workspace: required("GSDV_WORKSPACE_DIR")?.into(),
        agent_id: required("GSDV_AGENT_ID")?,
        token: required(token_env)?,
        as_k: flags.as_k,
        cwd: std::env::current_dir().ok(),
        codex_thread: std::env::var(crate::terminal_launch::CODEX_THREAD_ID_ENV)
            .ok()
            .filter(|thread| !thread.is_empty()),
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
pub fn call_with(_: &str, _: Command, _: CallFlags) -> Result<Value> {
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
