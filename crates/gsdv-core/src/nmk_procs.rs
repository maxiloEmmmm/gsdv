//! Find and stop every process an NMK agent started, including detached ones.
//!
//! Each agent process gets `GSDV_NMK_PROC=<workspace>/<agent>/<generation>` in its
//! environment. Children inherit it through fork/exec, `nohup`, `setsid` and double
//! forks, so a scan of the process table finds them even after they changed process
//! group, session or parent (PPID 1). Live descendants of a marked process are taken
//! too, which covers children started with a cleared environment (`env -i`).
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

/// Environment variable carrying the marker, e.g. GSDV_NMK_PROC=3f2a…/k2/9c1e….
pub const MARKER_ENV: &str = "GSDV_NMK_PROC";
/// Time between SIGTERM and SIGKILL, e.g. a test runner gets 3 s to clean up and a
/// `make lease-hold` gets time to release its lease (docs/lease-protocol.md asks for 3 s).
const GRACE: Duration = Duration::from_secs(3);
/// The lease protocol's hold target (docs/lease-protocol.md): an argv word of the process that
/// keeps a project lease alive, e.g. `make -s --no-print-directory lease-hold LEASE=5c28`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const LEASE_HOLD: &[u8] = b"lease-hold";

/// Marker of one agent generation, e.g. (/ws, "k2", 7) -> "3f2a…/k2/00…07".
pub fn marker(workspace: &Path, agent: &str, generation: u128) -> String {
    format!("{}{generation:032x}", agent_prefix(workspace, agent))
}

/// Prefix of every generation of one agent, e.g. (/ws, "k2") -> "3f2a…/k2/".
pub fn agent_prefix(workspace: &Path, agent: &str) -> String {
    format!("{}{agent}/", workspace_prefix(workspace))
}

/// Prefix of every agent of one workspace, e.g. /ws -> "3f2a…/".
pub fn workspace_prefix(workspace: &Path) -> String {
    format!("{}/", super::nmk_worktree::workspace_hash(workspace))
}

/// One row of the process table owned by this user, e.g. pid 812 under 1 marked k2.
#[derive(Debug, Clone)]
struct Proc {
    /// Process ID.
    pid: i32,
    /// Parent process ID (1 after `nohup … &` from an exited shell).
    ppid: i32,
    /// Value of [`MARKER_ENV`], when set.
    marker: Option<String>,
    /// Short command name, e.g. "ruby".
    name: String,
    /// One of its argv words is [`LEASE_HOLD`], e.g. `make lease-hold LEASE=5c28`.
    lease_hold: bool,
}

/// Choose processes to stop: marked with a prefix and not kept, plus their live descendants.
/// Example: prefixes ["ws/k2/"], keep [] -> k2's ruby (PPID 1) and its children.
fn select(table: &[Proc], prefixes: &[String], keep: &BTreeSet<String>) -> Vec<Proc> {
    let me = std::process::id() as i32;
    let mut chosen: BTreeSet<i32> = table
        .iter()
        .filter(|proc| {
            proc.marker.as_deref().is_some_and(|marker| {
                !keep.contains(marker) && prefixes.iter().any(|p| marker.starts_with(p))
            })
        })
        .map(|proc| proc.pid)
        .collect();
    loop {
        let before = chosen.len();
        for proc in table {
            // A child carrying a kept marker belongs to a newer generation; leave it.
            let kept = proc.marker.as_deref().is_some_and(|m| keep.contains(m));
            if !kept && chosen.contains(&proc.ppid) {
                chosen.insert(proc.pid);
            }
        }
        if chosen.len() == before {
            break;
        }
    }
    chosen.remove(&me);
    chosen.remove(&1);
    table
        .iter()
        .filter(|proc| chosen.contains(&proc.pid))
        .cloned()
        .collect()
}

/// Stop the selected processes: SIGTERM, a grace period, then SIGKILL for survivors.
/// Returns what was signalled, e.g. [(812, "ruby"), (813, "sleep")].
pub async fn stop_marked(prefixes: Vec<String>, keep: Vec<String>) -> Vec<(i32, String)> {
    let keep: BTreeSet<String> = keep.into_iter().collect();
    let first = scan_async().await;
    let targets = select(&first, &prefixes, &keep);
    if targets.is_empty() {
        return Vec::new();
    }
    for proc in &targets {
        signal(proc.pid, Signal::Term);
    }
    tokio::time::sleep(GRACE).await;
    // Rescan so a recycled PID that is no longer ours is never killed. Only the processes
    // signalled above (same PID and marker) and what they spawned meanwhile are killed: an
    // agent generation started during the grace (pause, then resume within the grace) is not ours.
    let second = scan_async().await;
    let signalled: BTreeMap<i32, Option<String>> = targets
        .iter()
        .map(|proc| (proc.pid, proc.marker.clone()))
        .collect();
    let parents: BTreeMap<i32, i32> = second.iter().map(|proc| (proc.pid, proc.ppid)).collect();
    let ours = |proc: &Proc| {
        if signalled
            .get(&proc.pid)
            .is_some_and(|marker| *marker == proc.marker)
        {
            return true;
        }
        // A descendant of a signalled process, e.g. a runner it forked during the grace.
        let mut pid = proc.pid;
        for _ in 0..64 {
            let Some(&parent) = parents.get(&pid) else {
                return false;
            };
            if parent <= 1 {
                return false;
            }
            if signalled.contains_key(&parent) {
                return true;
            }
            pid = parent;
        }
        false
    };
    for proc in select(&second, &prefixes, &keep)
        .into_iter()
        .filter(|proc| ours(proc))
    {
        signal(proc.pid, Signal::Kill);
    }
    targets
        .into_iter()
        .map(|proc| (proc.pid, proc.name))
        .collect()
}

/// Agents of one workspace whose process tree holds a project lease: a live process with the
/// argv word `lease-hold` that carries the agent's marker or descends from a process that does.
/// `workspace` is [`workspace_prefix`]. Example: k2 runs `make lease-hold LEASE=5c28` as a
/// background task -> {"k2"}; gsdv's own Suite hold (marker …/suite/…) -> {"suite"}.
pub async fn lease_holders(workspace: String) -> BTreeSet<String> {
    holders(&scan_async().await, &workspace)
}

/// Owners of the lease holds in `table` under the marker prefix `workspace` (see
/// [`lease_holders`]). Example: hold 812 (ppid 800 marked "ws/k2/…") -> {"k2"}.
fn holders(table: &[Proc], workspace: &str) -> BTreeSet<String> {
    let by_pid: BTreeMap<i32, &Proc> = table.iter().map(|proc| (proc.pid, proc)).collect();
    table
        .iter()
        .filter(|proc| proc.lease_hold)
        .filter_map(|hold| {
            // The nearest marked process up the tree (a cleared environment loses the marker).
            let mut at = hold;
            for _ in 0..64 {
                if let Some(rest) = at.marker.as_deref().and_then(|m| m.strip_prefix(workspace)) {
                    return rest.split('/').next().map(str::to_owned);
                }
                at = by_pid.get(&at.ppid).filter(|parent| parent.pid > 1)?;
            }
            None
        })
        .collect()
}

/// Read the process table on the blocking pool, e.g. ~800 rows on a busy Mac.
async fn scan_async() -> Vec<Proc> {
    crate::task::spawn_blocking(scan).await.unwrap_or_default()
}

/// Signals used by [`stop_marked`].
#[derive(Clone, Copy)]
enum Signal {
    /// Polite stop, e.g. lets a test runner remove its scratch files.
    Term,
    /// Forced stop after the grace period.
    Kill,
}

/// Send a signal, ignoring processes that already exited, e.g. (812, Term) -> kill(812, 15).
#[cfg(unix)]
fn signal(pid: i32, signal: Signal) {
    let number = match signal {
        Signal::Term => libc::SIGTERM,
        Signal::Kill => libc::SIGKILL,
    };
    // SAFETY: kill(2) only takes integers; a stale PID yields ESRCH, which is ignored.
    unsafe {
        libc::kill(pid, number);
    }
}

/// No process control off Unix, e.g. Windows -> no-op.
#[cfg(not(unix))]
fn signal(_pid: i32, _signal: Signal) {}

/// Process table of this user on macOS via libproc and KERN_PROCARGS2.
#[cfg(target_os = "macos")]
fn scan() -> Vec<Proc> {
    use std::mem::{size_of, zeroed};
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    // SAFETY: a null buffer asks for the PID count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut pids = vec![0 as libc::pid_t; count.max(0) as usize + 64];
    // SAFETY: the buffer holds pids.len() PIDs and its byte size is passed.
    let listed = unsafe {
        libc::proc_listallpids(
            pids.as_mut_ptr().cast(),
            (pids.len() * size_of::<libc::pid_t>()) as libc::c_int,
        )
    };
    pids.truncate(listed.max(0) as usize);
    let mut args = vec![0_u8; arg_max()];
    let mut table = Vec::with_capacity(pids.len());
    for pid in pids {
        // SAFETY: proc_bsdinfo is plain data; all-zero is a valid value.
        let mut info: libc::proc_bsdinfo = unsafe { zeroed() };
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        // SAFETY: `info` is a writable proc_bsdinfo of `size` bytes.
        let read = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                (&mut info as *mut libc::proc_bsdinfo).cast(),
                size,
            )
        };
        if read != size || info.pbi_uid != uid {
            continue;
        }
        let name: String = info
            .pbi_comm
            .iter()
            .take_while(|c| **c != 0)
            .map(|c| *c as u8 as char)
            .collect();
        let (marker, lease_hold) = procargs(pid, &mut args);
        table.push(Proc {
            pid,
            ppid: info.pbi_ppid as i32,
            marker,
            name,
            lease_hold,
        });
    }
    table
}

/// Size of the KERN_PROCARGS2 buffer, e.g. 1 MiB on macOS.
#[cfg(target_os = "macos")]
fn arg_max() -> usize {
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    let mut value: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    // SAFETY: `value` is a writable c_int and `size` holds its length.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&mut value as *mut libc::c_int).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 && value > 0 {
        value as usize
    } else {
        1 << 20
    }
}

/// Marker from a process's environment and whether an argv word is [`LEASE_HOLD`], e.g. pid of
/// k2's ruby -> (Some("3f2a…/k2/…"), false); its `make lease-hold LEASE=5c28` -> (Some(…), true).
#[cfg(target_os = "macos")]
fn procargs(pid: i32, buffer: &mut [u8]) -> (Option<String>, bool) {
    procargs_read(pid, buffer).unwrap_or_default()
}

/// Read KERN_PROCARGS2 of `pid` (see [`procargs`]); None when the kernel refuses (another user,
/// a zombie). Layout: argc (i32), exec path, NUL padding, argc args, then the environment.
#[cfg(target_os = "macos")]
fn procargs_read(pid: i32, buffer: &mut [u8]) -> Option<(Option<String>, bool)> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = buffer.len();
    // SAFETY: `buffer` is writable for `size` bytes; the kernel shrinks `size` to the result.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size < 4 {
        return None;
    }
    let data = &buffer[..size];
    let argc = i32::from_ne_bytes(data[..4].try_into().ok()?).max(0) as usize;
    let rest = &data[4..];
    let rest = &rest[rest.iter().position(|b| *b == 0)?..];
    let rest = &rest[rest.iter().position(|b| *b != 0)?..];
    let mut fields = rest.split(|b| *b == 0);
    // `fold`, not `any`: every argument is consumed so the environment follows.
    let lease_hold = fields
        .by_ref()
        .take(argc)
        .fold(false, |found, arg| found || arg == LEASE_HOLD);
    Some((marker_in(fields), lease_hold))
}

/// Process table of this user on Linux via /proc.
#[cfg(target_os = "linux")]
fn scan() -> Vec<Proc> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut table = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<i32>().ok())
        else {
            continue;
        };
        let dir = entry.path();
        if std::fs::metadata(&dir).map_or(true, |meta| meta.uid() != uid) {
            continue;
        }
        let Ok(stat) = std::fs::read_to_string(dir.join("stat")) else {
            continue;
        };
        // "pid (comm) state ppid …"; comm may contain spaces, so split after the last ')'.
        let Some((head, tail)) = stat.rsplit_once(')') else {
            continue;
        };
        let name = head.split_once('(').map_or("", |(_, n)| n).to_owned();
        let ppid = tail
            .split_whitespace()
            .nth(1)
            .and_then(|p| p.parse().ok())
            .unwrap_or(0);
        let environ = std::fs::read(dir.join("environ")).unwrap_or_default();
        let cmdline = std::fs::read(dir.join("cmdline")).unwrap_or_default();
        table.push(Proc {
            pid,
            ppid,
            marker: marker_in(environ.split(|b| *b == 0)),
            name,
            lease_hold: cmdline.split(|b| *b == 0).any(|arg| arg == LEASE_HOLD),
        });
    }
    table
}

/// No process table elsewhere, e.g. Windows -> nothing is stopped.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn scan() -> Vec<Proc> {
    Vec::new()
}

/// Find `GSDV_NMK_PROC=…` among NUL-separated `KEY=VALUE` strings, stopping at the first empty one.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn marker_in<'a>(mut env: impl Iterator<Item = &'a [u8]>) -> Option<String> {
    let key = format!("{MARKER_ENV}=");
    env.find_map(|entry| {
        if entry.is_empty() {
            return Some(None);
        }
        entry
            .strip_prefix(key.as_bytes())
            .map(|value| Some(String::from_utf8_lossy(value).into_owned()))
    })
    .flatten()
}
