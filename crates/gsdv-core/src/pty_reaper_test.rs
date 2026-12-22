use super::reap;
use alacritty_terminal::event::{VoidListener, WindowSize};
use alacritty_terminal::event_loop::EventLoop;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, test::TermSize};
use alacritty_terminal::tty;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Open a terminal running `script` and return the child's pid and the PTY reader thread.
/// Example: ("exit") -> (4242, thread that ends once 4242 exited).
fn terminal(script: &str) -> (u32, std::thread::JoinHandle<impl Send + use<>>) {
    let options = tty::Options {
        shell: Some(tty::Shell::new(
            "/bin/sh".into(),
            vec!["-c".into(), script.into()],
        )),
        ..tty::Options::default()
    };
    let size = WindowSize {
        num_lines: 24,
        num_cols: 80,
        cell_width: 8,
        cell_height: 16,
    };
    let pty = tty::new(&options, size, 0).expect("open a PTY");
    let pid = pty.child().id();
    let term = Term::new(Config::default(), &TermSize::new(80, 24), VoidListener);
    let term = Arc::new(FairMutex::new(term));
    let reader = EventLoop::new(term, VoidListener, pty, false, false).expect("event loop");
    (pid, reader.spawn())
}

/// Whether `pid` is still in the process table, exiting or unreaped included.
fn exists(pid: u32) -> bool {
    // SAFETY: signal 0 only checks.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// Close terminals whose child prints while it exits and leaves a process with the terminal open,
/// as an agent CLI does; every child must be gone soon, and so must the runtime when gsdv quits
/// (`quit`) right after the close. Example: 100 closes, half of them at the quit -> none left.
#[test]
fn a_child_that_prints_while_exiting_never_holds_up_the_close_or_the_quit() {
    let script = "(trap '' HUP; sleep 5) & trap 'printf bye; exit 0' HUP; printf up; while :; do sleep 0.05; done";
    for quit in [false, true] {
        for _ in 0..5 {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap();
            let children: Vec<u32> = (0..10)
                .map(|_| {
                    let (pid, reader) = terminal(script);
                    std::thread::sleep(Duration::from_millis(60));
                    reap(runtime.handle(), pid, reader);
                    pid
                })
                .collect();
            let start = Instant::now();
            if quit {
                let (done, ended) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    drop(runtime);
                    let _ = done.send(());
                });
                ended
                    .recv_timeout(Duration::from_secs(5))
                    .expect("the runtime shuts down");
            }
            while children.iter().any(|pid| exists(*pid)) {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "children left exiting: {children:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}
