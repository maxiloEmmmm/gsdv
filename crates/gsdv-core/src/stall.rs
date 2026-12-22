//! Writes down what gsdv does when its screen stands still, because nothing is left of it once the
//! user has killed it. A thread of its own looks every second at the heartbeats of the loop thread
//! and of the terminal writer; when one has been busy with the same thing for [`STALL`], the
//! stacks of all threads go to a file under `stalls/` beside the store.
//!
//! A plain thread, not a task: the runtime may be what is stuck.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use uiloop::Pulse;

/// How long one event, draw or write may take before it is written down.
const STALL: Duration = Duration::from_secs(5);
/// How often the heartbeats are looked at.
const TICK: Duration = Duration::from_secs(1);
/// Longest wait for the program that reads the stacks; the machine may be short of memory.
#[cfg(target_os = "macos")]
const SAMPLE_LIMIT: Duration = Duration::from_secs(60);
/// Stall files kept, the newest ones.
const KEEP: usize = 10;
/// Test seam: while this file exists, [`hold`] does not return.
/// Example: `GSDV_STALL_HOLD_FILE=/tmp/hold`.
const HOLD_ENV: &str = "GSDV_STALL_HOLD_FILE";

/// A stall that was written down and is not over yet.
struct Open {
    /// Which piece of work it is (`uiloop::Busy::began`).
    began: u64,
    /// Its name, e.g. "CheckFiles".
    what: &'static str,
    /// When it began.
    since: Instant,
}

/// Watch these heartbeats until gsdv ends. Example: the TUI's loop and its terminal writer; a
/// CheckFiles event that takes 20 s -> one file in `~/.gsdv/stalls/` after 5 s, one line in
/// gsdv.log naming it and one when the loop moves again.
pub fn watch(pulses: Vec<Arc<Pulse>>) {
    // Tests without a store of their own leave no files.
    let Some(dir) = crate::data::gsdv_store_path()
        .and_then(|store| store.parent().map(|parent| parent.join("stalls")))
    else {
        return;
    };
    let watcher = std::thread::Builder::new().name("gsdv-stall".into());
    if let Err(error) = watcher.spawn(move || run(&dir, &pulses)) {
        log::warn!("no stall recorder: {error}");
    }
}

/// The watcher thread. Example: nothing stuck -> one atomic load per heartbeat and second.
fn run(dir: &Path, pulses: &[Arc<Pulse>]) {
    let mut open: Vec<Option<Open>> = pulses.iter().map(|_| None).collect();
    let mut looked = Instant::now();
    loop {
        std::thread::sleep(TICK);
        let away = looked.elapsed();
        looked = Instant::now();
        if away > STALL {
            // This thread only sleeps: the whole process stood still, and what the loop was doing
            // meanwhile says nothing.
            log::warn!(
                "gsdv did not run for {} s: it was stopped, or the machine had no memory or CPU for it",
                away.as_secs()
            );
            continue;
        }
        for (pulse, open) in pulses.iter().zip(&mut open) {
            let busy = pulse.busy();
            if let Some(stall) = open.as_ref()
                && busy.is_none_or(|busy| busy.began != stall.began)
            {
                let took = stall.since.elapsed().as_secs();
                log::warn!("stall over: {} took about {took} s", stall.what);
                *open = None;
            }
            let Some(busy) = busy.filter(|busy| open.is_none() && busy.lasted >= STALL) else {
                continue;
            };
            let what = busy.what;
            *open = Some(Open {
                began: busy.began,
                what,
                since: Instant::now().checked_sub(busy.lasted).unwrap_or(looked),
            });
            match record(dir, what, busy.lasted) {
                Ok(path) => log::warn!("stall: {what} takes over 5 s, see {}", path.display()),
                Err(error) => log::warn!("stall: {what} takes over 5 s, not recorded: {error}"),
            }
            // Reading the stacks took a while; that was not a standstill.
            looked = Instant::now();
        }
    }
}

/// Write one stall file and drop the oldest beyond [`KEEP`].
/// Example: (…/stalls, "draw", 5.3 s) -> …/stalls/2026-12-22T22-46-01.123-16161.txt.
fn record(dir: &Path, what: &str, lasted: Duration) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = crate::file_sink::local_stamp(crate::file_sink::now_ms());
    // Without the UTC offset, and no colon in a file name.
    let name = stamp.get(..23).unwrap_or(&stamp).replace(':', "-");
    let path = dir.join(format!("{name}-{}.txt", std::process::id()));
    let mut file = std::fs::File::create(&path)?;
    writeln!(
        file,
        "{stamp}\ngsdv {}, pid {}\n{what} has been running for {:.1} s\n",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        lasted.as_secs_f32()
    )?;
    if let Err(error) = stacks(&mut file) {
        writeln!(file, "no stacks: {error}")?;
    }
    prune(dir);
    Ok(path)
}

/// Append the stacks of all threads. Example: main thread in `write` -> its call graph ends there.
#[cfg(target_os = "macos")]
fn stacks(file: &mut std::fs::File) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut sample = Command::new("/usr/bin/sample")
        .args([&std::process::id().to_string(), "1", "-file", "/dev/stdout"])
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    while sample.try_wait()?.is_none() {
        if started.elapsed() > SAMPLE_LIMIT {
            sample.kill()?;
            sample.wait()?;
            writeln!(file, "sample did not finish in {SAMPLE_LIMIT:?}")?;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Append what the kernel says about every thread. Example: main thread in a blocked write ->
/// "wchan: n_tty_write", "syscall: 1 0x1 …"; `stack` needs root and is left out otherwise.
#[cfg(target_os = "linux")]
fn stacks(file: &mut std::fs::File) -> std::io::Result<()> {
    for task in std::fs::read_dir("/proc/self/task")? {
        let task = task?.path();
        writeln!(file, "thread {}", task.display())?;
        for part in ["comm", "wchan", "syscall", "stack"] {
            if let Ok(text) = std::fs::read_to_string(task.join(part)) {
                writeln!(file, "{part}: {}", text.trim_end())?;
            }
        }
    }
    Ok(())
}

/// No way to read stacks here. Example: Windows -> only the head of the file.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn stacks(file: &mut std::fs::File) -> std::io::Result<()> {
    writeln!(file, "no stacks on this system")
}

/// Delete the oldest files beyond [`KEEP`]; their names sort by time.
/// Example: 12 files -> the 10 newest stay.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    files.sort();
    let old = files.len().saturating_sub(KEEP);
    for path in &files[..old] {
        let _ = std::fs::remove_file(path);
    }
}

/// Test seam: block the calling thread while the file named by [`HOLD_ENV`] exists; without the
/// variable this only reads a static. Example: E2E writes /tmp/hold and lets the terminal report
/// its focus -> the loop stands in CheckFiles until the file is deleted.
pub(crate) fn hold() {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    let file = FILE.get_or_init(|| std::env::var_os(HOLD_ENV).map(PathBuf::from));
    while file.as_ref().is_some_and(|file| file.exists()) {
        std::thread::sleep(Duration::from_millis(50));
    }
}
