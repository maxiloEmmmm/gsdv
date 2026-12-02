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

/// One line for one file, e.g. (~/.gsdv/gsdv.log, "… WARN …").
type Line = (PathBuf, String);

/// Shared sending side plus the receiver until the writer takes it.
struct Sink {
    /// Producer side used by every caller.
    tx: UnboundedSender<Line>,
    /// Consumer side, taken once by [`start`].
    rx: Mutex<Option<UnboundedReceiver<Line>>>,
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
pub(crate) fn append(path: &Path, line: String) {
    use std::sync::atomic::Ordering;
    let sink = sink();
    if !sink.started.load(Ordering::Relaxed)
        && sink.early.fetch_add(1, Ordering::Relaxed) >= EARLY_LINES
    {
        return;
    }
    let _ = sink.tx.send((path.to_owned(), line));
}

/// Start the single writer on `runtime`; later calls do nothing.
/// Example: GUI start -> lines logged during startup are flushed first.
pub(crate) fn start(runtime: &tokio::runtime::Handle) {
    let Some(mut rx) = sink().rx.lock().ok().and_then(|mut rx| rx.take()) else {
        return;
    };
    sink()
        .started
        .store(true, std::sync::atomic::Ordering::Relaxed);
    runtime.spawn(async move {
        // Known sizes avoid a metadata call per line.
        let mut sizes: HashMap<PathBuf, u64> = HashMap::new();
        let mut batch = Vec::new();
        while rx.recv_many(&mut batch, 256).await > 0 {
            for (path, line) in batch.drain(..) {
                write_line(&mut sizes, &path, &line).await;
            }
        }
    });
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
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Local timestamp with its UTC offset, shared by gsdv.log, events.jsonl (`time`) and the
/// pause notes, e.g. 1_764_633_600_123 at UTC+8 -> "2025-12-02T08:00:00.123+08:00".
pub(crate) fn local_stamp(ms: u64) -> String {
    let offset = local_offset(ms / 1000);
    let shifted = (ms as i64 + offset * 1000).max(0) as u64;
    let sign = if offset < 0 { '-' } else { '+' };
    let minutes = offset.abs() / 60;
    format!(
        "{}{sign}{:02}:{:02}",
        civil(shifted),
        minutes / 60,
        minutes % 60
    )
}

/// UTC timestamp, e.g. 1_764_633_600_123 -> "2025-12-02T00:00:00.123Z".
pub(crate) fn utc_stamp(ms: u64) -> String {
    format!("{}Z", civil(ms))
}

/// Seconds east of UTC at a Unix time in the process time zone (TZ, /etc/localtime),
/// e.g. Asia/Shanghai -> 28800; 0 when the zone cannot be read.
fn local_offset(secs: u64) -> i64 {
    #[cfg(unix)]
    {
        let time = secs as libc::time_t;
        // SAFETY: localtime_r only writes the caller-owned `tm`; both pointers are valid.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&time, &mut tm) }.is_null() {
            return tm.tm_gmtoff as i64;
        }
    }
    let _ = secs;
    0
}

/// Calendar date and time of milliseconds since the epoch, no zone suffix,
/// e.g. 1_764_633_600_123 -> "2025-12-02T00:00:00.123".
fn civil(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil-from-days (Howard Hinnant): proleptic Gregorian date of a day count.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        ms % 1000
    )
}
