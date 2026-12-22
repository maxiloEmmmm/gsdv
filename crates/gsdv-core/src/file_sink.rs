//! Append-only text files written off the UI thread: the gsdv log and NMK event journals.
//!
//! Callers only push a line into a channel; one task on the background runtime appends
//! lines in arrival order and rotates a file once it passes [`ROTATE_BYTES`].
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Size after which `x.log` becomes `x.log.1` (one generation kept), e.g. 8 MiB.
const ROTATE_BYTES: u64 = 8 * 1024 * 1024;
/// Lines buffered before the writer starts; older ones are dropped beyond this.
const EARLY_LINES: usize = 10_000;

/// What the writer gets, in order.
enum Job {
    /// One line for one file, e.g. (~/.gsdv/gsdv.log, "… WARN …").
    Line(PathBuf, String),
    /// Tell the sender that every line before this is written.
    Flush(tokio::sync::oneshot::Sender<()>),
}

/// Shared sending side plus the receiver until the writer takes it.
struct Sink {
    /// Producer side used by every caller.
    tx: UnboundedSender<Job>,
    /// Consumer side, taken once by [`start`].
    rx: Mutex<Option<UnboundedReceiver<Job>>>,
    /// Lines queued before [`start`], to bound memory when no writer ever runs.
    early: std::sync::atomic::AtomicUsize,
    /// Whether the writer task runs.
    started: std::sync::atomic::AtomicBool,
}

/// The process-wide sink, created on first use.
fn sink() -> &'static Sink {
    static SINK: OnceLock<Sink> = OnceLock::new();
    SINK.get_or_init(|| {
        let (tx, rx) = unbounded_channel();
        Sink {
            tx,
            rx: Mutex::new(Some(rx)),
            early: Default::default(),
            started: Default::default(),
        }
    })
}

/// Queue `line` for `path` without blocking, e.g. append(log, "x") -> written later.
/// A trailing newline is added by the writer.
pub fn append(path: &Path, line: String) {
    use std::sync::atomic::Ordering;
    let sink = sink();
    if !sink.started.load(Ordering::Relaxed)
        && sink.early.fetch_add(1, Ordering::Relaxed) >= EARLY_LINES
    {
        return;
    }
    let _ = sink.tx.send(Job::Line(path.to_owned(), line));
}

/// Start the single writer on `runtime`; later calls do nothing.
/// Example: GUI start -> lines logged during startup are flushed first.
pub fn start(runtime: &tokio::runtime::Handle) {
    let Some(mut rx) = sink().rx.lock().ok().and_then(|mut rx| rx.take()) else {
        return;
    };
    sink()
        .started
        .store(true, std::sync::atomic::Ordering::Relaxed);
    crate::task::spawn_on(&runtime, async move {
        // Known sizes avoid a metadata call per line.
        let mut sizes: HashMap<PathBuf, u64> = HashMap::new();
        let mut batch = Vec::new();
        while rx.recv_many(&mut batch, 256).await > 0 {
            for job in batch.drain(..) {
                match job {
                    Job::Line(path, line) => write_line(&mut sizes, &path, &line).await,
                    Job::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        }
    });
}

/// Wait at most a second until the lines queued so far are written, when gsdv ends. Example: quit
/// right after the journal's `close` row -> the row is in events.jsonl.
pub fn flush_on_exit(runtime: &tokio::runtime::Handle) {
    let sink = sink();
    if !sink.started.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (done, written) = tokio::sync::oneshot::channel();
    if sink.tx.send(Job::Flush(done)).is_ok() {
        let wait = std::time::Duration::from_secs(1);
        let _ = runtime.block_on(async move { tokio::time::timeout(wait, written).await });
    }
}

/// Append one line, rotating first when the file is full.
/// Example: gsdv.log at 8 MiB -> renamed to gsdv.log.1, line starts a new gsdv.log.
async fn write_line(sizes: &mut HashMap<PathBuf, u64>, path: &Path, line: &str) {
    let size = match sizes.get(path) {
        Some(size) => *size,
        None => tokio::fs::metadata(path).await.map_or(0, |meta| meta.len()),
    };
    let size = if size >= ROTATE_BYTES {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = tokio::fs::rename(path, &old).await;
        0
    } else {
        size
    };
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await;
    let Ok(mut file) = file else {
        // Unwritable (disk full, removed folder): drop the line, never block or panic.
        sizes.remove(path);
        return;
    };
    let mut bytes = line.as_bytes().to_vec();
    bytes.push(b'\n');
    if file.write_all(&bytes).await.is_ok() {
        sizes.insert(path.to_owned(), size + bytes.len() as u64);
    } else {
        sizes.remove(path);
    }
}

/// Unix time in milliseconds, e.g. 1_764_633_600_000.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Local timestamp with its UTC offset, shared by gsdv.log, events.jsonl (`time`) and the
/// pause notes, e.g. 1_764_633_600_123 at UTC+8 -> "2025-12-02T08:00:00.123+08:00".
pub fn local_stamp(ms: u64) -> String {
    let utc = chrono::DateTime::from_timestamp_millis(ms as i64).unwrap_or_default();
    utc.with_timezone(&chrono::Local)
        .format("%Y-%m-%dT%H:%M:%S%.3f%:z")
        .to_string()
}
