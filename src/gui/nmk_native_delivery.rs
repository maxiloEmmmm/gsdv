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

/// Select which queued inputs gsdv can retire, e.g. c2 after its initial dispatch.
pub(crate) enum QueueCleanup {
    /// Reset a manager before recovery from the workspace ledger.
    ManagerRecovery,
    /// Drop previous workflow inputs from a parked worker's session.
    ParkedWorker,
    /// Drop the standalone initial request after the manager dispatched plan zero.
    DispatchedChange {
        /// Workspace change ID.
        change: String,
        /// Originating requirement ID.
        source: String,
        /// Original request recorded in the workspace ledger.
        text: String,
    },
}

/// Reminder attached to collaborative inputs, e.g. a workspace change wakes M for one pass.
const MANAGER_TURN_HINT: &str = "\n\nUse one current registry snapshot to handle these events. Resolve and dispatch everything actionable before checking individual reports. A waiting result, approval, or resource ends your turn. The corresponding notification starts the next turn.";

/// Clear matching provider inputs, e.g. retire c2 without removing its later amendment.
pub(crate) async fn clear_codex_queue(
    cwd: &Path,
    env: &HashMap<String, String>,
    thread: &str,
    cleanup: QueueCleanup,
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
    loop {
        let mut cursor = None::<String>;
        let mut stale_ids = Vec::new();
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
            for row in rows.iter().filter(|row| cleanup.matches(row)) {
                let id = row["id"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("Codex queue entry has no ID"))?;
                stale_ids.push(id.to_owned());
            }
            // In selective mode, scan every page before deleting from the same queue.
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            if matches!(&cleanup, QueueCleanup::ManagerRecovery) || cursor.is_none() {
                break;
            }
        }
        if stale_ids.is_empty() {
            return Ok(());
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
        if matches!(&cleanup, QueueCleanup::DispatchedChange { .. }) {
            // During a live M turn the provider can also consume queue items. Retire only
            // the IDs already inspected and leave later submissions for their own dispatch.
            return Ok(());
        }
    }
}

impl QueueCleanup {
    /// Identify a removable submission, e.g. a queued c2 amendment is kept after c2 dispatch.
    fn matches(&self, row: &serde_json::Value) -> bool {
        match self {
            Self::ManagerRecovery => true,
            Self::ParkedWorker => worker_workflow_input(row),
            Self::DispatchedChange {
                change,
                source,
                text,
            } => {
                let Some([item]) = row["input"].as_array().map(Vec::as_slice) else {
                    return false;
                };
                item["type"] == "text"
                    && item["text"].as_str().is_some_and(|input| {
                        input.split_once('\n').is_some_and(|(header, body)| {
                            header.starts_with(&format!("[NMK change {change} from {source}; "))
                                && header.ends_with(']')
                                && body.strip_suffix(MANAGER_TURN_HINT) == Some(text.as_str())
                        })
                    })
            }
        }
    }
}

/// Recognize the single-text messages gsdv queues to a worker. Example: an NMK assignment
/// envelope matches, while text followed by an image is ordinary provider input.
fn worker_workflow_input(row: &serde_json::Value) -> bool {
    let Some([item]) = row["input"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let Some((header, _)) = item["text"].as_str().and_then(|text| text.split_once('\n')) else {
        return false;
    };
    item["type"] == "text"
        && header.ends_with(']')
        && [
            "[NMK assignment ",
            "[NMK resume ",
            "[NMK message from ",
            "[NMK resource ",
            "[NMK execution answer ",
            "[NMK answer ",
        ]
        .iter()
        .any(|prefix| header.starts_with(*prefix))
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
pub(crate) struct DeliveryReceipt(watch::Receiver<Option<Result<(), String>>>);

impl DeliveryReceipt {
    /// Wait for the provider, e.g. a rejected queue operation returns its error.
    pub(crate) async fn result(mut self) -> Result<(), String> {
        self.0
            .wait_for(Option::is_some)
            .await
            .map_err(|_| "NMK delivery interrupted".to_owned())?
            .clone()
            .expect("waited for delivery result")
    }

    /// Check whether this assignment needs another delivery, e.g. a provider rejected it.
    pub(crate) fn failed(&self) -> bool {
        match self.0.borrow().as_ref() {
            Some(result) => result.is_err(),
            None => self.0.has_changed().is_err(),
        }
    }
}

/// A message waiting for the native provider, e.g. an assignment sent during SessionStart.
struct PendingDelivery {
    /// Text passed verbatim to the provider.
    text: String,
    /// Completion channel for this message.
    reply: watch::Sender<Option<Result<(), String>>>,
    /// Startup may outlast an ordinary peer request. Keep recovery until registration or exit.
    startup_recovery: bool,
}

/// Rejection shared by the command handler and transport while workspace persistence is unavailable.
pub(crate) const STORAGE_PAUSED: &str = "NMK is paused until workspace storage recovers";

/// Provider-owned side channel discovered when this node's actual CLI starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NativeAddress {
    /// Current Codex thread UUID from its session metadata.
    Codex(String),
    /// Current Claude session's local inbox address from its SessionStart hook.
    Claude(PathBuf),
}

/// Scope the queue to one live process generation, e.g. reopening a node creates a fresh queue.
pub(crate) struct NativeDelivery {
    /// Ordered incoming peer messages, including those sent before the session is ready.
    messages: mpsc::UnboundedSender<PendingDelivery>,
    /// Latest provider endpoint for this process.
    address: watch::Sender<Option<Result<NativeAddress, String>>>,
    /// Dispatch worker. Cancelling it also drops queued commands for this generation.
    worker: JoinHandle<()>,
}
impl NativeDelivery {
    /// Start an idle queue, e.g. first dispatch while Codex is still starting.
    pub(crate) fn spawn(
        handle: &Handle,
        cwd: PathBuf,
        env: HashMap<String, String>,
        paused: watch::Receiver<bool>,
        manager: bool,
        on_error: impl Fn(String) + Send + 'static,
    ) -> Self {
        let (messages, mut incoming) = mpsc::unbounded_channel::<PendingDelivery>();
        let (address, mut registered) =
            watch::channel::<Option<Result<NativeAddress, String>>>(None);
        let worker = handle.spawn(async move {
            let mut deferred = None;
            loop {
                let message = match deferred.take() {
                    Some(message) => message,
                    None => match incoming.recv().await {
                        Some(message) => message,
                        None => break,
                    },
                };
                let startup_recovery = message.startup_recovery;
                let mut messages = vec![message];
                let mut text = messages[0].text.clone();
                if manager && !startup_recovery {
                    // A burst of K results and N amendments needs one scheduling pass. Keep
                    // each original envelope and its receipt so no decision is lost in the batch.
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    while messages.len() < 16
                        && let Ok(message) = incoming.try_recv()
                    {
                        if message.startup_recovery || text.len() + message.text.len() > 24 * 1024 {
                            deferred = Some(message);
                            break;
                        }
                        text.push_str("\n\n");
                        text.push_str(&message.text);
                        messages.push(message);
                    }
                    if messages.len() > 1 {
                        // Live cleanup only recognizes standalone initial requests. A batch
                        // can contain a newer amendment or result that still needs attention.
                        text.insert_str(0, "[NMK batch]\n");
                    }
                    text.push_str(MANAGER_TURN_HINT);
                }
                let deliver = async {
                    anyhow::ensure!(!*paused.borrow(), STORAGE_PAUSED);
                    // SessionStart can race the first peer send. A new address wakes this worker.
                    let destination = registered
                        .wait_for(Option::is_some)
                        .await?
                        .clone()
                        .expect("waited for node address")
                        .map_err(anyhow::Error::msg)?;
                    anyhow::ensure!(!*paused.borrow(), STORAGE_PAUSED);
                    tokio::time::timeout(Duration::from_secs(15), async {
                        match destination {
                            NativeAddress::Codex(thread) => {
                                queue_codex(&cwd, &env, &thread, &text).await
                            }
                            NativeAddress::Claude(socket) => post_claude(&socket, &text).await,
                        }
                    })
                    .await?
                };
                let result = if startup_recovery {
                    // The launch owns this wait and aborts it on Stop, exit, or workspace close.
                    deliver.await
                } else {
                    tokio::time::timeout(Duration::from_secs(15), deliver)
                        .await
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("provider confirmation timed out")))
                }
                .map_err(|error| format!("NMK delivery failed: {error:#}"));
                if let Err(error) = &result {
                    on_error(error.clone());
                }
                for message in messages {
                    message.reply.send_replace(Some(result.clone()));
                }
            }
        });
        Self {
            messages,
            address,
            worker,
        }
    }

    /// Bind this node's endpoint, e.g. Claude SessionStart -> absolute inbox socket path.
    pub(crate) fn register(&self, address: NativeAddress) {
        self.address.send_replace(Some(Ok(address)));
    }

    /// Fail waiting sends when the provider omits its inbox. Example: Claude in bare mode.
    pub(crate) fn unavailable(&self, reason: String) {
        self.address.send_replace(Some(Err(reason)));
    }

    /// Enqueue peer input without touching the PTY, e.g. assign work while the user types.
    pub(crate) fn send(&self, text: String) -> Result<DeliveryReceipt, String> {
        self.send_pending(text, false)
    }

    /// Reserve the first manager turn through a slow provider launch. Example: register after 36s.
    pub(crate) fn send_recovery(&self, text: String) -> Result<(), String> {
        self.send_pending(text, true).map(|_| ())
    }

    /// Append one pending delivery. Example: normal send -> provider receipt.
    fn send_pending(
        &self,
        text: String,
        startup_recovery: bool,
    ) -> Result<DeliveryReceipt, String> {
        if let Some(Err(reason)) = &*self.address.borrow() {
            return Err(reason.clone());
        }
        let (reply, receipt) = watch::channel(None);
        self.messages
            .send(PendingDelivery {
                text,
                reply,
                startup_recovery,
            })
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

/// Submit a versioned peer envelope to the receiver's Inbox. Example: a held message stays subject
/// to the receiving Claude's inbound policy and can be approved from its native terminal.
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
