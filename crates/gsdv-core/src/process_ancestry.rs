//! Which processes a process descends from. gsdv names the caller of a socket connection by
//! this: the peer's ancestors lead to the agent terminal gsdv started. A process whose parent
//! exited was reparented and has lost its line (tests/e2e/third_party/codex_process_tree.sh).

/// One process, told apart from a later one that got the same pid by its start time.
/// Example: {pid: 4242, started: 1766370000123456}.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcId {
    /// Process ID, e.g. 4242.
    pub pid: u32,
    /// Start time as the kernel records it: microseconds since the epoch on macOS, clock ticks
    /// since boot on Linux. Only compared for equality.
    pub started: u64,
}

/// One row read from the kernel. Example: {id: {4242, …}, parent: 4100}.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    /// The process.
    id: ProcId,
    /// Its parent's pid now, e.g. 1 once its own parent exited.
    parent: u32,
}

/// Most levels [`ancestry`] climbs; a real chain (CLI, shells, wrappers) is under 20.
const MAX_DEPTH: usize = 64;

/// The process with this pid now; None when it is gone, a zombie or unreadable.
/// Example: 4242 (a running codex) -> Some({4242, started}); 999999 -> None.
pub fn identify(pid: u32) -> Option<ProcId> {
    read(pid).map(|row| row.id)
}

/// Parent pid of a running process; None when it is gone or unreadable.
/// Example: the pid of a shell's child -> Some(that shell's pid); 999999 -> None.
pub fn parent_pid(pid: u32) -> Option<u32> {
    read(pid).map(|row| row.parent)
}

/// `pid` and its ancestors, nearest first, below this gsdv process (or init). Each parent is
/// taken only when its child still names it after it was read, so a pid reused meanwhile never
/// enters the line. Example: `gsdv nmk` in m1's shell -> [cli, sh, codex, node]; a process
/// whose parent exited -> [itself]; a gone one -> [].
pub fn ancestry(pid: u32) -> Vec<ProcId> {
    let mut line = Vec::new();
    let Some(mut row) = read(pid) else {
        return line;
    };
    let own = std::process::id();
    while line.len() < MAX_DEPTH {
        line.push(row.id);
        if row.parent <= 1 || row.parent == own {
            break;
        }
        let Some(parent) = read(row.parent) else {
            break;
        };
        if read(row.id.pid) != Some(row) {
            break;
        }
        row = parent;
    }
    line
}

/// Read one process from the kernel. Example: a codex under pid 4100 -> Some({codex, 4100}).
#[cfg(target_os = "macos")]
fn read(pid: u32) -> Option<Row> {
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: proc_bsdinfo is plain data; all-zero is a valid value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: proc_pidinfo writes at most `size` bytes into `info`.
    let read = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast(),
            size,
        )
    };
    (read == size).then_some(Row {
        id: ProcId {
            pid,
            started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        },
        parent: info.pbi_ppid,
    })
}

/// Read one process from `/proc/<pid>/stat`; a zombie counts as gone.
/// Example: "42 (my cmd) S 7 … 98765 …" -> Some({{42, 98765}, 7}).
#[cfg(target_os = "linux")]
fn read(pid: u32) -> Option<Row> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name may hold spaces and parentheses: fields resume after the last ')', at
    // field 3 (state); the parent is field 4, the start time field 22.
    let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
    if matches!(*fields.first()?, "Z" | "X") {
        return None;
    }
    Some(Row {
        id: ProcId {
            pid,
            started: fields.get(19)?.parse().ok()?,
        },
        parent: fields.get(1)?.parse().ok()?,
    })
}

/// No lookup on other systems. Example: any pid -> None.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn read(_pid: u32) -> Option<Row> {
    None
}
