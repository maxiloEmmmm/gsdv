//! Loopback transport. A connection carries one newline-terminated JSON command.
//! Responses have a one-byte status (0 success, 1 error), a big-endian u32
//! length, and either JSON, PNG (screenshot), or a UTF-8 error message.
use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use egui::{ColorImage, Context};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    runtime::{Builder, Runtime},
    sync::{Semaphore, mpsc, oneshot},
    time::timeout,
};

use super::{Command, inspector::Inspector, trace};

const MAX_COMMAND: usize = 64 * 1024;
const MAX_REPLY: usize = 128 * 1024 * 1024;
const FRAME_TIMEOUT: Duration = Duration::from_secs(12);
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECTIONS: usize = 8;

/// One request delivered at the next viewport pass. Example: List -> widget array.
pub(super) struct Job {
    /// Operation to execute on the UI thread.
    pub command: Command,
    /// Completes after the inspector has observed the resulting frame.
    pub reply: oneshot::Sender<Result<Payload, String>>,
}

/// Result produced by the inspector, before wire encoding.
pub(super) enum Payload {
    /// Structured inspection data.
    Json(serde_json::Value),
    /// Shared pixels delivered by the renderer.
    Image(Arc<ColorImage>),
}

/// Owns the inspection endpoint for a host window. Dropping it shuts the service down.
#[must_use = "keep the server alive for as long as the viewport should accept commands"]
pub struct Server {
    /// Bound endpoint, including the chosen port for an ephemeral bind.
    addr: SocketAddr,
    /// Runtime owned by the host so the plugin never retains its own egui context.
    runtime: Option<Runtime>,
}

impl Server {
    /// Returns the actual listening endpoint. Example: port 0 -> 127.0.0.1:52431.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Server {
    /// Closing the host cancels pending socket tasks without waiting on PNG compression.
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Registers the inspector for one root viewport. Example: 127.0.0.1:0 -> an owned server.
pub fn attach(ctx: &Context, addr: SocketAddr) -> io::Result<Server> {
    require_loopback(addr)?;
    let listener = std::net::TcpListener::bind(addr)?;
    let addr = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("egui-devtools")
        .enable_all()
        .build()?;
    let listener = {
        let _enter = runtime.enter();
        TcpListener::from_std(listener)?
    };
    let (jobs, queue) = mpsc::channel(CONNECTIONS);
    ctx.add_plugin(Inspector::new(queue));
    // egui drops duplicate plugins. Inspect the receiver after registration so
    // two concurrent attachments cannot both report a working endpoint.
    if jobs.is_closed() {
        runtime.shutdown_background();
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "viewport already has an inspector",
        ));
    }
    ctx.add_plugin(trace::Tracer::default());
    runtime.spawn(serve(listener, jobs, ctx.clone()));
    Ok(Server {
        addr,
        runtime: Some(runtime),
    })
}

/// Restricts inspection and input injection to a local window. Example: 0.0.0.0 -> error.
fn require_loopback(addr: SocketAddr) -> io::Result<()> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a loopback IP address",
        ))
    }
}

/// Accepts a bounded number of simultaneous clients. Example: idle client + screenshot client.
async fn serve(listener: TcpListener, jobs: mpsc::Sender<Job>, ctx: Context) {
    let slots = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let Ok(slot) = slots.clone().acquire_owned().await else {
            break;
        };
        let (mut stream, _) = match listener.accept().await {
            Ok(peer) => peer,
            Err(_) => {
                // Descriptor exhaustion can be transient; avoid spinning the runtime.
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let jobs = jobs.clone();
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _slot = slot;
            let result = handle(&mut stream, jobs, ctx).await;
            let (status, bytes) = match result {
                Ok(bytes) if bytes.len() <= MAX_REPLY => (0, bytes),
                Ok(_) => (1, b"inspection response exceeds size limit".to_vec()),
                Err(err) => (1, err.to_string().into_bytes()),
            };
            let _ = timeout(SOCKET_TIMEOUT, async {
                stream.write_u8(status).await?;
                stream.write_u32(bytes.len() as u32).await?;
                stream.write_all(&bytes).await
            })
            .await;
        });
    }
}

/// Reads one command, wakes its viewport, and encodes the answer. Example: screenshot -> PNG.
async fn handle(
    stream: &mut TcpStream,
    jobs: mpsc::Sender<Job>,
    ctx: Context,
) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let mut reader = BufReader::new(stream.take((MAX_COMMAND + 1) as u64));
    timeout(SOCKET_TIMEOUT, reader.read_until(b'\n', &mut line)).await??;
    if line.len() > MAX_COMMAND || line.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a JSON command line of at most 64 KiB",
        ));
    }
    let command = serde_json::from_slice(&line)?;
    if let Command::Trace { duration_ms } = command {
        // Trace an idle host without waking it to receive the command or deliver the result.
        return trace::record(&ctx, duration_ms, stream).await;
    }
    let capture = matches!(command, Command::Screenshot);
    let (reply, mut result) = oneshot::channel();
    jobs.try_send(Job { command, reply })
        .map_err(io::Error::other)?;
    ctx.request_repaint_of(egui::ViewportId::ROOT);
    // On an idle wgpu window GPU readback may need another submission to dispatch its
    // map callback. Wake only the requested viewport until the pixels arrive or we time out.
    let payload = timeout(FRAME_TIMEOUT, async {
        if capture {
            loop {
                if let Ok(reply) = timeout(Duration::from_millis(25), &mut result).await {
                    return reply;
                }
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
        result.await
    })
    .await?
    .map_err(io::Error::other)?
    .map_err(io::Error::other)?;
    match payload {
        Payload::Json(value) => Ok(serde_json::to_vec(&value)?),
        Payload::Image(pixels) => tokio::task::spawn_blocking(move || encode_png(&pixels)).await?,
    }
}

/// Converts premultiplied renderer pixels to standard PNG RGBA. Example: frame -> PNG bytes.
fn encode_png(pixels: &ColorImage) -> io::Result<Vec<u8>> {
    let mut rgba = Vec::with_capacity(pixels.pixels().len() * 4);
    for pixel in pixels.pixels() {
        rgba.extend_from_slice(&pixel.to_srgba_unmultiplied());
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            &rgba,
            pixels.width() as u32,
            pixels.height() as u32,
            ExtendedColorType::Rgba8,
        )
        .map_err(io::Error::other)?;
    Ok(png)
}

/// Sends a single command to a local inspector. Example: Screenshot -> encoded PNG bytes.
/// Other successful commands return a UTF-8 JSON document.
pub async fn request(addr: SocketAddr, command: &Command) -> io::Result<Vec<u8>> {
    require_loopback(addr)?;
    let measurement = match command {
        Command::Trace { duration_ms } => Duration::from_millis(duration_ms.get().into()),
        _ => Duration::ZERO,
    };
    let mut command = serde_json::to_vec(command)?;
    command.push(b'\n');
    if command.len() > MAX_COMMAND {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "command exceeds 64 KiB",
        ));
    }
    timeout(measurement + FRAME_TIMEOUT + 3 * SOCKET_TIMEOUT, async {
        let mut stream = TcpStream::connect(addr).await?;
        stream.write_all(&command).await?;
        let status = stream.read_u8().await?;
        let size = stream.read_u32().await? as usize;
        if size > MAX_REPLY || status > 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid devtools response header",
            ));
        }
        let mut bytes = vec![0; size];
        stream.read_exact(&mut bytes).await?;
        if status == 1 {
            return Err(io::Error::other(
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
        }
        Ok(bytes)
    })
    .await?
}
