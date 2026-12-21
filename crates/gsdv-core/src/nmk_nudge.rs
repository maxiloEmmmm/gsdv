//! The fixed "看看 inbox" nudge gsdv sends an idle M with unread mail: the two transports, one
//! per CLI. Which M gets one and when is the runtime's business.
use std::{collections::HashMap, path::Path, process::Stdio};
use tokio::process::Command;

/// Queue text into a live Codex thread with `codex queue`; a busy thread takes it as its next
/// turn, independent of what the user is typing.
/// Example: (cwd, env, "0199…", "看看 inbox") -> Ok once codex exits 0; exit 1 -> Err with its
/// stderr.
pub async fn queue_codex(
    cwd: &Path,
    env: &HashMap<String, String>,
    thread: &str,
    text: &str,
) -> anyhow::Result<()> {
    let output = Command::new("codex")
        .args(["queue", "--thread", thread])
        .arg(format!("--message={text}"))
        .current_dir(cwd)
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "codex queue exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Submit a versioned peer envelope to a Claude session's inbox socket. The envelope attests no
/// permission mode, so a bypass session would hold it for review; gsdv launches its NMK agents
/// with `crossSessionInbound: "accept"` (`terminal_host`), so it reaches Claude.
/// Example: (/tmp/claude-…/inbox.sock, "看看 inbox") -> one queued user turn in that session.
#[cfg(unix)]
pub async fn post_claude(path: &Path, text: &str) -> anyhow::Result<()> {
    use tokio::{io::AsyncWriteExt, net::UnixStream};
    anyhow::ensure!(path.is_absolute(), "Claude inbox path must be absolute");
    let id = format!("{:032x}", rand::random::<u128>());
    let message_id = format!(
        "{}-{}-4{}-a{}-{}",
        &id[..8],
        &id[8..12],
        &id[13..16],
        &id[17..20],
        &id[20..]
    );
    let payload = serde_json::json!({
        "msgV":1,"msg_id":message_id,"type":"user","priority":"next",
        "message":{"role":"user","content":text}
    });
    let mut bytes = serde_json::to_vec(&payload)?;
    bytes.push(b'\n');
    let mut socket = UnixStream::connect(path).await?;
    socket.write_all(&bytes).await?;
    socket.shutdown().await?;
    Ok(())
}

/// Builds without Unix sockets have no Claude inbox, e.g. Windows -> Err.
#[cfg(not(unix))]
pub async fn post_claude(_path: &Path, _text: &str) -> anyhow::Result<()> {
    anyhow::bail!("Claude NMK nudges require a Unix inbox socket")
}
