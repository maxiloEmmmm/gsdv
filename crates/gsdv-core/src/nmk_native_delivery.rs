//! Deliver NMK peer messages to a native interactive agent without writing into its terminal composer.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{ChildStdin, ChildStdout, Command},
    runtime::Handle,
    sync::{mpsc, watch},
    task::JoinHandle,
};

/// Drop every gsdv envelope still queued in a Codex thread, keeping user input.
/// Example: 64 old "消息在 /tmp/gsdv/…" messages + 1 typed prompt -> only the typed prompt remains.
pub async fn clear_codex_queue(
    cwd: &Path,
    env: &HashMap<String, String>,
    thread: &str,
) -> anyhow::Result<()> {
    let mut server = Command::new("codex")
        .args(["app-server", "--listen", "stdio://"])
        .current_dir(cwd)
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = server.stdin.take().expect("piped stdin");
    let mut output = BufReader::new(server.stdout.take().expect("piped stdout")).lines();
    call_codex_server(
        &mut input,
        &mut output,
        1,
        "initialize",
        serde_json::json!({
            "clientInfo": {"name": "gsdv", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi": true},
        }),
    )
    .await?;
    input.write_all(b"{\"method\":\"initialized\"}\n").await?;

    let mut request_id = 2;
    let mut cursor = None::<String>;
    let mut stale_ids = Vec::new();
    // Scan every page before deleting from the same queue.
    loop {
        let page = call_codex_server(
            &mut input,
            &mut output,
            request_id,
            "thread/queue/list",
            serde_json::json!({"threadId": thread, "limit": 100, "cursor": cursor}),
        )
        .await?;
        request_id += 1;
        let rows = page["data"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Codex returned no queue data"))?;
        for row in rows.iter().filter(|row| workflow_input(row)) {
            let id = row["id"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("Codex queue entry has no ID"))?;
            stale_ids.push(id.to_owned());
        }
        cursor = page["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    for id in stale_ids {
        call_codex_server(
            &mut input,
            &mut output,
            request_id,
            "thread/queue/delete",
            serde_json::json!({"threadId": thread, "queuedSubmissionId": id}),
        )
        .await?;
        request_id += 1;
    }
    Ok(())
}

/// Codex queue item type of plain text input.
const TEXT_INPUT: &str = "text";
/// First characters of a multi-line gsdv envelope header, e.g. "[NMK digest for m1 · 2 events]";
/// gsdv now delivers those as a file line, but an older gsdv may have queued them.
const ENVELOPE_START: &str = "[NMK ";

/// Whether a user message is something gsdv delivered, not something the user typed.
/// Example: "消息在 /tmp/gsdv/3f2a…/9c1e….agent.md" -> true;
/// "[NMK digest for k2 · 1 events]\n…" -> true; "提交开发吧" -> false.
pub fn is_envelope(text: &str) -> bool {
    crate::agent_files::names_file(text)
        || text
            .split_once('\n')
            .is_some_and(|(header, _)| header.starts_with(ENVELOPE_START) && header.ends_with(']'))
}

/// Recognize a single-text message gsdv queued, while text followed by an image is ordinary
/// provider input. Example: [{"type":"text","text":"消息在 /tmp/gsdv/…agent.md"}] -> true.
fn workflow_input(row: &serde_json::Value) -> bool {
    let Some([item]) = row["input"].as_array().map(Vec::as_slice) else {
        return false;
    };
    item["type"] == TEXT_INPUT && item["text"].as_str().is_some_and(is_envelope)
}

/// Request a Codex app-server operation, ignoring unrelated notifications.
/// Example: queue list -> its JSON result.
async fn call_codex_server(
    input: &mut ChildStdin,
    output: &mut Lines<BufReader<ChildStdout>>,
    id: u64,
    method: &str,
    params: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let request = serde_json::json!({"id": id, "method": method, "params": params});
    input.write_all(request.to_string().as_bytes()).await?;
    input.write_all(b"\n").await?;
    while let Some(line) = output.next_line().await? {
        let response: serde_json::Value = serde_json::from_str(&line)?;
        if response["id"].as_u64() != Some(id) {
            continue;
        }
        anyhow::ensure!(
            response.get("error").is_none(),
            "Codex {method}: {}",
            response["error"]["message"]
                .as_str()
                .unwrap_or("unknown error")
        );
        return response
            .get("result")
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Codex {method} returned no result"));
    }
    anyhow::bail!("Codex app-server exited during {method}");
}

/// Provider completion observed by the socket and the tracked worker assignment.
#[derive(Clone)]
pub struct DeliveryReceipt(watch::Receiver<Option<Result<(), String>>>);

impl DeliveryReceipt {
    /// Wait for the provider, e.g. a rejected queue operation returns its error.
    pub async fn result(mut self) -> Result<(), String> {
        self.0
            .wait_for(Option::is_some)
            .await
            .map_err(|_| "NMK delivery interrupted".to_owned())?
            .clone()
            .expect("waited for delivery result")
    }
}

/// A message waiting for the native provider, e.g. a digest handed over after SessionStart.
struct PendingDelivery {
    /// Text for the provider: one line goes verbatim, more lines go through an agent file.
    text: String,
    /// Completion channel for this message.
    reply: watch::Sender<Option<Result<(), String>>>,
}

/// Rejection shared by the command handler and transport while workspace persistence is unavailable.
pub const STORAGE_PAUSED: &str = "NMK is paused until workspace storage recovers";

/// Provider-owned side channel discovered when this node's actual CLI starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeAddress {
    /// Current Codex thread UUID from its session metadata.
    Codex(String),
    /// Current Claude session's local inbox address from its SessionStart hook.
    Claude(PathBuf),
}

/// Scope the queue to one live process generation, e.g. reopening a node creates a fresh queue.
/// Batching and dedupe live in the app mailbox; this only hands one text to the provider.
pub struct NativeDelivery {
    /// Ordered outgoing digests, including those sent before the session is ready.
    messages: mpsc::UnboundedSender<PendingDelivery>,
    /// Latest provider endpoint for this process.
    address: watch::Sender<Option<Result<NativeAddress, String>>>,
    /// Dispatch worker. Cancelling it also drops queued commands for this generation.
    worker: JoinHandle<()>,
}
impl NativeDelivery {
    /// Start an idle queue, e.g. first digest while Codex is still starting. `workspace` owns
    /// the agent files multi-line texts are written to; `cwd` is where provider commands run.
    pub fn spawn(
        handle: &Handle,
        workspace: PathBuf,
        cwd: PathBuf,
        env: HashMap<String, String>,
        paused: watch::Receiver<bool>,
        on_error: impl Fn(String) + Send + 'static,
    ) -> Self {
        let (messages, mut incoming) = mpsc::unbounded_channel::<PendingDelivery>();
        let (address, mut registered) =
            watch::channel::<Option<Result<NativeAddress, String>>>(None);
        let worker = crate::task::spawn_on(&handle, async move {
            while let Some(message) = incoming.recv().await {
                let deliver = async {
                    anyhow::ensure!(!*paused.borrow(), STORAGE_PAUSED);
                    // The app flushes only after registration; this wait covers a re-register.
                    let destination = registered
                        .wait_for(Option::is_some)
                        .await?
                        .clone()
                        .expect("waited for node address")
                        .map_err(anyhow::Error::msg)?;
                    anyhow::ensure!(!*paused.borrow(), STORAGE_PAUSED);
                    // A multi-line text goes into an agent file; the terminal shows one line.
                    let text = if message.text.contains('\n') {
                        let (workspace, text) = (workspace.clone(), message.text.clone());
                        let file = crate::task::spawn_blocking(move || {
                            crate::agent_files::write(&workspace, &text)
                        })
                        .await??;
                        crate::agent_files::message_line(&file)
                    } else {
                        message.text.clone()
                    };
                    match destination {
                        NativeAddress::Codex(thread) => {
                            queue_codex(&cwd, &env, &thread, &text).await
                        }
                        NativeAddress::Claude(socket) => post_claude(&socket, &text).await,
                    }
                };
                let result = tokio::time::timeout(Duration::from_secs(15), deliver)
                    .await
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("provider confirmation timed out")))
                    .map_err(|error| format!("NMK delivery failed: {error:#}"));
                if let Err(error) = &result {
                    on_error(error.clone());
                }
                message.reply.send_replace(Some(result));
            }
        });
        Self {
            messages,
            address,
            worker,
        }
    }

    /// Bind this node's endpoint, e.g. Claude SessionStart -> absolute inbox socket path.
    pub fn register(&self, address: NativeAddress) {
        self.address.send_replace(Some(Ok(address)));
    }

    /// Fail waiting sends when the provider omits its inbox. Example: Claude in bare mode.
    pub fn unavailable(&self, reason: String) {
        self.address.send_replace(Some(Err(reason)));
    }

    /// Hand one digest to the provider without touching the PTY, e.g. while the user types.
    pub fn send(&self, text: String) -> Result<DeliveryReceipt, String> {
        if let Some(Err(reason)) = &*self.address.borrow() {
            return Err(reason.clone());
        }
        let (reply, receipt) = watch::channel(None);
        self.messages
            .send(PendingDelivery { text, reply })
            .map_err(|_| "NMK delivery worker stopped".to_owned())?;
        Ok(DeliveryReceipt(receipt))
    }
}
impl Drop for NativeDelivery {
    /// Stop outstanding work when a node closes or its process generation changes.
    fn drop(&mut self) {
        self.worker.abort();
    }
}

/// Queue text into the live Codex thread, e.g. a busy thread consumes it independently of TUI input.
async fn queue_codex(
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

/// Submit a versioned peer envelope to the receiver's Inbox. The envelope attests no permission
/// mode, so a bypass node would hold it for review; gsdv launches its nodes with
/// `crossSessionInbound: "accept"` (`terminal_host`), so it reaches Claude.
/// Example: a digest -> one queued user turn in the node's Claude session.
#[cfg(unix)]
async fn post_claude(path: &Path, text: &str) -> anyhow::Result<()> {
    use tokio::{io::AsyncWriteExt, net::UnixStream};
    anyhow::ensure!(path.is_absolute(), "Claude inbox path must be absolute");
    let id = rand::random::<u128>();
    let id = format!("{id:032x}");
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

/// Surface the missing transport on builds without Unix sockets.
#[cfg(not(unix))]
async fn post_claude(_path: &Path, _text: &str) -> anyhow::Result<()> {
    anyhow::bail!("Claude NMK delivery requires a Unix inbox socket")
}
