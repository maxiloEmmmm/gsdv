//! Live Suite diagnostics and cancellation scoped to the invoking command.

use anyhow::{Result, bail};
use tokio::sync::mpsc;

/// A probe's progress receiver belongs to its socket. Automatic gates have no observer.
#[derive(Default)]
pub struct Progress {
    /// Dropping the receiver cancels exactly this invocation.
    sender: Option<mpsc::Sender<Vec<u8>>>,
    /// Bytes dropped because the observer fell behind, reported with the next delivery.
    skipped: std::sync::atomic::AtomicUsize,
}

impl Progress {
    /// Open a bounded stream for one run, e.g. K2's c4 probe (only the Unix socket serves runs).
    #[cfg(unix)]
    pub(super) fn channel() -> (Self, mpsc::Receiver<Vec<u8>>) {
        let (sender, receiver) = mpsc::channel(16);
        (
            Self {
                sender: Some(sender),
                skipped: Default::default(),
            },
            receiver,
        )
    }

    /// Forward available bytes without ever waiting, so a slow observer cannot stall the
    /// Suite; bytes that do not fit are counted and announced once there is room again.
    /// Example: a full queue drops a Cargo line, the next send starts with "[… skipped]".
    pub(crate) fn send(&self, bytes: &[u8]) {
        use std::sync::atomic::Ordering;
        let Some(sender) = &self.sender else {
            return;
        };
        let skipped = self.skipped.swap(0, Ordering::Relaxed);
        let mut chunk = Vec::with_capacity(bytes.len() + 48);
        if skipped > 0 {
            chunk.extend_from_slice(
                format!("\n[gsdv: {skipped} bytes of output skipped]\n").as_bytes(),
            );
        }
        chunk.extend_from_slice(bytes);
        if sender.try_send(chunk).is_err() {
            self.skipped
                .fetch_add(skipped + bytes.len(), Ordering::Relaxed);
        }
    }

    /// Detect a closed probe socket before starting more work, e.g. before a retry.
    pub(crate) fn is_cancelled(&self) -> bool {
        self.sender.as_ref().is_some_and(mpsc::Sender::is_closed)
    }

    /// Wait for the invoking CLI to exit, e.g. Ctrl-C while waiting for a desktop.
    pub(crate) async fn cancelled(&self) {
        match &self.sender {
            Some(sender) => sender.closed().await,
            None => std::future::pending().await,
        }
    }

    /// Drop a pending reservation on disconnect, e.g. release its place in the slot queue.
    pub(crate) async fn wait<T>(&self, future: impl Future<Output = T>) -> Result<T> {
        tokio::select! {
            biased;
            _ = self.cancelled() => bail!("Suite probe cancelled"),
            result = future => Ok(result),
        }
    }
}

/// Read base64 diagnostic lines followed by the ordinary JSON reply, e.g. compiler bytes then Passed.
#[cfg(unix)]
pub(super) async fn read_reply(stream: tokio::net::UnixStream) -> Result<super::Reply> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::io::Write;
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut lines = BufReader::new(stream).lines();
    while let Some(line) = lines.next_line().await? {
        if line.starts_with('"') {
            let encoded: &str = serde_json::from_str(&line)?;
            std::io::stderr().write_all(&STANDARD.decode(encoded)?)?;
        } else {
            return Ok(serde_json::from_str(&line)?);
        }
    }
    bail!("gsdv closed the connection before the Suite replied")
}

/// Drain all progress before the final reply. EOF from the CLI cancels even a silent recipe.
#[cfg(unix)]
pub(super) async fn forward(
    stream: &mut tokio::net::UnixStream,
    mut progress: mpsc::Receiver<Vec<u8>>,
) -> std::io::Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut peer, mut output) = stream.split();
    tokio::select! {
        _ = peer.read_u8() => Err(std::io::ErrorKind::ConnectionAborted.into()),
        result = async {
            while let Some(bytes) = progress.recv().await {
                let line = format!("\"{}\"\n", STANDARD.encode(bytes));
                output.write_all(line.as_bytes()).await?;
            }
            Ok(())
        } => result,
    }
}
