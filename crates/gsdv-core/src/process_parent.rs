//! Parent process lookup, for telling a gsdv Agent from a CLI started inside it.

/// Parent pid of a running process; None when it is gone or unreadable.
///
/// Example: the pid of a shell's child -> Some(that shell's pid); 999999 -> None.
#[cfg(target_os = "macos")]
pub fn parent_pid(pid: u32) -> Option<u32> {
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: proc_pidinfo writes at most `size` bytes into the zeroed struct.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let read = libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast(),
            size,
        );
        (read == size).then_some(info.pbi_ppid)
    }
}

/// Parent pid of a running process, from `/proc/<pid>/stat`; None when it is gone.
///
/// Example: "/proc/42/stat" = "42 (my cmd) S 7 …" -> Some(7).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name may hold spaces and parentheses: fields resume after the last ')'.
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// No portable lookup off Unix. Example: any pid -> None.
#[cfg(not(unix))]
pub fn parent_pid(_pid: u32) -> Option<u32> {
    None
}
