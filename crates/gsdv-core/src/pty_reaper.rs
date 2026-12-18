//! Ends the child of a closed terminal even when it ignores SIGHUP.
//!
//! alacritty's `Pty::drop` sends SIGHUP and then blocks in `wait()`. A child that ignores the
//! hangup (seen with Claude) then lives on for days, and keeps its terminal open, because the
//! dropping thread never gets past `wait()`. Here the PTY owner returned by the reader thread is
//! held until the child has exited: SIGHUP first, SIGKILL of its process group after a short grace.
//! Everything runs as an async task: nothing blocks the UI thread or holds a thread per child.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

/// How long the PTY reader thread may take to stop, and a hung-up child to exit.
const GRACE: Duration = Duration::from_secs(2);
/// How often the reader thread and the child are looked at while waiting.
const POLL: Duration = Duration::from_millis(20);

/// A child process as seen without reaping it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Child {
    /// Still running.
    Running,
    /// Exited and waiting to be reaped by its owner.
    Exited,
    /// Already reaped (or not a child of this process).
    Gone,
}

/// The PTY owner of one closed terminal, kept until its child has exited.
struct Pending<T> {
    /// Child process id; alacritty starts it with `setsid`, so it is also its process group.
    pid: u32,
    /// What the reader thread returned; dropping it reaps the child (`Pty::drop`).
    owner: Option<T>,
}

impl<T> Drop for Pending<T> {
    /// Kill a still running child before its owner's blocking `wait()`, e.g. when the runtime
    /// shuts down mid-grace. Example: child running -> SIGKILL to its group, then reap.
    fn drop(&mut self) {
        let Some(owner) = self.owner.take() else {
            return;
        };
        if child(self.pid) == Child::Running {
            kill_group(self.pid);
        }
        drop(owner);
    }
}

/// Stop the child of a terminal whose reader thread was told to shut down, without blocking.
///
/// `reader` is the PTY reader thread; it returns the owner of the PTY and its child.
/// Example: child exits on SIGHUP -> reaped at once; child ignores it -> its group gets
/// SIGKILL after 2 s; reader thread still busy after 2 s -> left to alacritty as before.
pub fn reap<T: Send + 'static>(runtime: &Handle, pid: u32, reader: JoinHandle<T>) {
    crate::task::spawn_on(runtime, async move {
        let start = Instant::now();
        while !reader.is_finished() {
            if start.elapsed() >= GRACE {
                // Dropping the handle detaches the thread: alacritty's own hangup and wait.
                return;
            }
            tokio::time::sleep(POLL).await;
        }
        // The thread has finished, so this join does not wait.
        let Ok(owner) = reader.join() else {
            return;
        };
        let mut pending = Pending {
            pid,
            owner: Some(owner),
        };
        if child(pid) != Child::Running {
            return;
        }
        hang_up(pid);
        let start = Instant::now();
        while child(pid) == Child::Running && start.elapsed() < GRACE {
            tokio::time::sleep(POLL).await;
        }
        if child(pid) == Child::Running {
            kill_group(pid);
            // SIGKILL ends it almost at once; wait here rather than in `Pty::drop`'s `wait()`.
            let start = Instant::now();
            while child(pid) == Child::Running && start.elapsed() < GRACE {
                tokio::time::sleep(POLL).await;
            }
        }
        // The owner's drop waits for the child (`Pty::drop`). A child stuck exiting (state `E`,
        // seen with a killed Codex) holds that wait for ever; on an async worker it would starve
        // the whole runtime (timers, every NMK background job), so it runs on the blocking pool.
        let owner = pending.owner.take();
        tokio::task::spawn_blocking(move || drop(owner));
    });
}

/// Look at a child without reaping it, so its pid cannot be reused while it is still ours.
///
/// Example: a live child -> Running; after `exit` -> Exited; after `wait` -> Gone.
fn child(pid: u32) -> Child {
    // SAFETY: waitid writes only into `info`; WNOWAIT leaves the child for its owner to reap.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        loop {
            if libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) == 0 {
                // WNOHANG with nothing to report leaves si_pid at 0.
                return if info.si_pid() == 0 {
                    Child::Running
                } else {
                    Child::Exited
                };
            }
            if std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                return Child::Gone;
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
