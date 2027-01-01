//! Keeps commands gsdv runs for the user away from the terminal gsdv itself runs in.
//!
//! A child shares its parent's controlling terminal. An interactive shell in a test script
//! (`zsh -ic …`), an ssh prompt or a `kill 0` in a script then acts on gsdv: the shell takes the
//! terminal's foreground, gsdv's next key read is answered with SIGTTIN, and the whole process
//! stands still until someone sends SIGCONT (tests/e2e/third_party/tui_own_terminal.sh).
use tokio::process::Command;

/// Start `command` in a session of its own, without a controlling terminal. For everything that
/// runs code of the user: NMK's test runs, extra tools, the user's own git and ssh setup.
/// Example: `sh -c "zsh -ic true"` -> zsh finds no terminal and leaves gsdv's alone; `kill 0` in
/// it reaches only its own processes.
pub fn own_session(command: &mut Command) -> &mut Command {
    #[cfg(unix)]
    // SAFETY: setsid is async-signal-safe and the closure touches no memory of the parent. It
    // cannot fail here: a fresh child leads no process group.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command
}
