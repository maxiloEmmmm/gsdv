//! The `log` backend of the app: lines go to `gsdv.log` next to the store, size-rotated.
//!
//! Without this, every `log::warn!` in gsdv was discarded (no logger was installed).
use super::file_sink;
use log::{LevelFilter, Log, Metadata, Record};
use std::path::PathBuf;

/// Whether a log target belongs to the gsdv app crates (gsdv, gsdv_core, gsdv_gui,
/// gsdv_tui), whose records pass at `info`; other crates' pass at `warn`.
/// Example: "gsdv_gui::workspace::gpu" -> true, "wgpu_core::device" -> false.
fn is_own_target(target: &str) -> bool {
    let root = target.split("::").next().unwrap_or_default();
    root == "gsdv" || root.starts_with("gsdv_")
}

/// Logger writing through [`file_sink`], e.g. warn from nmk -> one line in gsdv.log.
struct FileLogger {
    /// Destination, e.g. ~/.gsdv/gsdv.log.
    path: PathBuf,
    /// Floor for gsdv's own records, from `GSDV_LOG` (default info).
    own: LevelFilter,
    /// Floor for dependencies (wgpu, naga, …), at most `warn` to keep the file useful.
    deps: LevelFilter,
}

impl Log for FileLogger {
    /// Check the per-origin floor, e.g. wgpu info -> false, gsdv info -> true.
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let floor = if is_own_target(metadata.target()) {
            self.own
        } else {
            self.deps
        };
        metadata.level() <= floor
    }

    /// Queue one formatted line, e.g. "2026-12-02T09:02:03.004+08:00 WARN gsdv::gui::x: msg".
    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {}: {}",
            file_sink::local_stamp(file_sink::now_ms()),
            record.level(),
            record.target(),
            record.args()
        );
        file_sink::append(&self.path, line);
    }

    /// Nothing buffered here; the sink task writes as lines arrive.
    fn flush(&self) {}
}

/// Log file of this store, e.g. GSDV_STORE_PATH=/t/store.json -> /t/gsdv.log.
pub fn log_path() -> Option<PathBuf> {
    Some(super::data::gsdv_store_path()?.parent()?.join("gsdv.log"))
}

/// Install the logger once for app modes (GUI, TUI); CLI helpers stay silent. Panics are logged too.
/// `GSDV_LOG=debug|info|warn|error|off` sets gsdv's own floor, e.g. unset -> info.
pub fn install() {
    let Some(path) = log_path() else {
        return;
    };
    let own = std::env::var("GSDV_LOG")
        .ok()
        .and_then(|value| value.trim().parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::Info);
    let deps = own.min(LevelFilter::Warn);
    let logger = FileLogger { path, own, deps };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(own.max(deps));
        // A background panic is only printed over the TUI's screen and gone with the next frame.
        let print = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            log::error!("{info}");
            print(info);
        }));
        log::info!(
            "gsdv {} started, pid {}",
            env!("CARGO_PKG_VERSION"),
            std::process::id()
        );
    }
}
