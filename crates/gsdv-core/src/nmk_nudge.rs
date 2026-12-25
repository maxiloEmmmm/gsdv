//! The fixed nudges gsdv sends an M: "看看 inbox" for unread mail, and one for an M long
//! without a command that has work of its own left; and the two transports, one per CLI. Which M gets one and when is the runtime's business
//! (`workspace/nmk/nodes/nudge.rs`).
use std::{collections::HashMap, path::Path, path::PathBuf, process::Stdio, time::Duration};
use tokio::process::Command;

/// An M's first prompt at every launch: read the rules (a resumed session may hold older ones),
/// then the inbox, and act on it: told only to look, a new session often read the Resume mail and
/// stopped without starting its K. Example: `codex resume <id> … FIRST_TEXT`.
pub const FIRST_TEXT: &str = "gsdv 刚启动你：先运行 `\"${GSDV_BIN:-gsdv}\" nmk rules` 读规则，再运行 `\"${GSDV_BIN:-gsdv}\" nmk inbox`，信里要你做的现在就做（该派的 K 都派出去），做完再结束这一轮";

/// The first prompt of a main dialogue or N whose conversation a new session replaced (another
/// CLI or Codex provider): read it, say in one line what it took up, wait for the user.
/// Example: `codex … HANDOVER_TEXT` after its NS moved from Claude to Codex.
pub const HANDOVER_TEXT: &str = "你换了供应商，这是新会话，之前的对话没有带过来。先运行 `\"${GSDV_BIN:-gsdv}\" nmk rules` 读规则，再运行 `\"${GSDV_BIN:-gsdv}\" nmk history` 看之前和用户说到哪。看完只用一句话说你接上了什么，然后等用户。";

/// The first prompt of a document's N in a new session: the user just clicked the document. Example:
/// `codex … NODE_TEXT` after a click on task 「导出」 without an N; its role prompt names the document.
pub const NODE_TEXT: &str = "用户刚点开你负责的那份文档。先运行 `\"${GSDV_BIN:-gsdv}\" nmk rules` 读规则，再照角色提示从上到下读：它上面的文档，然后是它自己，用 `\"${GSDV_BIN:-gsdv}\" nmk docs <文档 ID>` 看它的归属和进度。看完只用一句话说它现在到哪，然后等用户；用户开口之前不做别的。gsdv 接着给你待确认时，照它做。";

/// The nudge for unread mail: look at the inbox, with the command.
/// Example: what `codex queue --message=…` carries.
pub const TEXT: &str = "看看 inbox：运行 `\"${GSDV_BIN:-gsdv}\" nmk inbox`";

/// The nudge for an M long without a command while steps or open changes of its own need it.
pub const TODO_TEXT: &str = "你闲了一阵，名下还有没做完的：运行 `\"${GSDV_BIN:-gsdv}\" nmk todo` 看一遍，没人做的派出去，派了没回话的 K 问一句进度；有未读先看 inbox。";

/// Longest wait for a transport, e.g. a `codex queue` that never exits fails after 15 s.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Where an M takes a nudge without its terminal: its CLI's own side channel.
/// Example: Codex thread "0199…" or Claude's /tmp/claude-…/inbox.sock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// The live Codex thread, for `codex queue --thread`.
    Codex(String),
    /// The Claude session's inbox socket (absolute path).
    Claude(PathBuf),
}

impl Address {
    /// The journal's name of the transport, e.g. Codex -> "queue", Claude -> "inbox".
    pub fn via(&self) -> &'static str {
        match self {
            Self::Codex(_) => "queue",
            Self::Claude(_) => "inbox",
        }
    }
}

/// Hand `text` to an M through its address, within [`TIMEOUT`]; `cwd` and `env` are the M's
/// launch folder and environment (for `codex queue`). Example: (Codex("0199…"), /w, env, TEXT) ->
/// Ok once codex exits 0; a refused socket -> Err("connection refused …").
pub async fn send(
    address: Address,
    cwd: PathBuf,
    env: HashMap<String, String>,
    text: &'static str,
) -> Result<(), String> {
    let deliver = async {
        match &address {
            Address::Codex(thread) => queue_codex(&cwd, &env, thread, text).await,
            Address::Claude(socket) => post_claude(socket, text).await,
        }
    };
    match tokio::time::timeout(TIMEOUT, deliver).await {
        Ok(result) => result.map_err(|error| format!("{error:#}")),
        Err(_) => Err(format!("no answer within {} s", TIMEOUT.as_secs())),
    }
}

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
    let output = crate::own_session::own_session(&mut Command::new("codex"))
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
