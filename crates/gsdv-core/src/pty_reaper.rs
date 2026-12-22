//! Ends the child of a closed terminal, also one that ignores SIGHUP.
//!
//! The PTY reader thread goes on reading until the child has exited, and reaps it. It must: on
//! macOS the exit of a session leader waits until its terminal's output is read, as long as any
//! other process has that terminal open. Such a child is past every signal, SIGKILL included, so
//! a reader stopped before the exit leaves it exiting (state `E`) for as long as the PTY is open,
//! and whoever waits for it hangs (gsdv did, when quitting).
//! Everything here runs as an async task: nothing blocks the UI thread or a worker.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

/// How long a hung-up child may take to exit before SIGKILL.
const GRACE: Duration = Duration::from_secs(2);
/// How often the reader thread is looked at while waiting.
const POLL: Duration = Duration::from_millis(20);

/// The child of one closed terminal and the thread reading its PTY, until the child has exited.
struct Closing<T> {
    /// Child process id; alacritty starts it with `setsid`, so it is also its process group.
    pid: u32,
    /// The PTY reader thread; it ends, having reaped the child, once that exited. Dropped, the
    /// thread goes on by itself and closes the PTY at its end.
    reader: JoinHandle<T>,
}

impl<T> Drop for Closing<T> {
    /// Kill a child that still runs, when its grace is over or the runtime shuts down before
    /// that (gsdv quits); nobody waits for it but its reader thread. Example: child running ->
    /// SIGKILL to its group; child gone -> nothing.
    fn drop(&mut self) {
        if is_running(self.pid) {
            kill_group(self.pid);
        }
    }
}

/// End the child of a closed terminal without blocking. `reader` is the PTY reader thread, still
/// reading: do not tell it to stop.
///
/// Example: child exits on SIGHUP -> reaped at once by its reader; child ignores it -> its group
/// gets SIGKILL after 2 s, or at once when gsdv quits; child gone before -> only the PTY closes.
pub fn reap<T: Send + 'static>(runtime: &Handle, pid: u32, reader: JoinHandle<T>) {
    let closing = Closing { pid, reader };
    crate::task::spawn_on(runtime, async move {
        if is_running(closing.pid) {
            hang_up(closing.pid);
        }
        let start = Instant::now();
        while !closing.reader.is_finished() && start.elapsed() < GRACE {
            tokio::time::sleep(POLL).await;
        }
    });
}

/// Whether a child of this process has not exited yet, without reaping it: a pid that is no longer
/// ours is never signalled. Example: a live child -> true; exited, reaped or not a child -> false.
fn is_running(pid: u32) -> bool {
    // SAFETY: waitid writes only into `info`; WNOWAIT leaves the child for its owner to reap.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        loop {
            if libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) == 0 {
                // WNOHANG with nothing to report leaves si_pid at 0.
                return info.si_pid() == 0;
            }
            if std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                return false;
            }
        }
    }
}

/// Send the hangup alacritty would send. Example: hang_up(4242) -> SIGHUP to pid 4242.
fn hang_up(pid: u32) {
    // SAFETY: plain signal send to our own unreaped child.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGHUP);
    }
}

/// Kill the child and everything still in its group. Example: 4242 -> SIGKILL to group 4242.
fn kill_group(pid: u32) {
    // SAFETY: the child is unreaped, so its pid (and group id) is still ours.
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
    }
}

#[cfg(test)]
#[path = "pty_reaper_test.rs"]
mod tests;
