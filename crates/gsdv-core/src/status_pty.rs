//! The PTY of an agent terminal with the Program Status reader on its output: what alacritty
//! reads passes through unchanged, reports go to the terminal runtime.
use crate::program_status::{ProgramStatus, StatusSignal};
use crate::pty_events::PtySignal;
use alacritty_terminal::event::{Event as PtyEvent, OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
use polling::{Event, PollMode, Poller};
use std::io::{self, ErrorKind, Read};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

/// How long the reader thread may go on without letting go of the emulator, which the UI thread
/// needs for a frame. Normal output never gets there (alacritty lets go every 64 kB); 64 kB of
/// REP sequences (`a ESC [65535b`) take over 4 s to parse.
const SLICE: Duration = Duration::from_millis(2);

/// A PTY whose output is also read for status reports, e.g. Codex's.
pub struct StatusPty {
    /// The PTY itself.
    pty: Pty,
    /// The reports of its program; None for a terminal without an agent (shell, Helix).
    status: Option<ProgramStatus>,
    /// Terminal id sent with every signal.
    id: u64,
    /// The terminal runtime's queue, the same one the emulator's events take: a support query
    /// is answered before the device attributes asked for right after it.
    tx: UnboundedSender<(u64, PtySignal)>,
    /// When the reads since the last pause began; None right after one.
    slice: Option<Instant>,
}

impl StatusPty {
    /// Wrap a PTY. Example: (pty, 7, tx, true) -> Codex's `state=working` reaches `tx`;
    /// `agent` false -> plain passthrough.
    pub fn new(pty: Pty, id: u64, tx: UnboundedSender<(u64, PtySignal)>, agent: bool) -> Self {
        Self {
            pty,
            status: agent.then(ProgramStatus::default),
            id,
            tx,
            slice: None,
        }
    }

    /// Whether to pause now, once per [`SLICE`]: alacritty then parses what it has, unlocks the
    /// emulator and, the PTY still being readable, comes straight back.
    /// Example: first read -> false; 3 ms of reading and parsing later -> true, then false again.
    fn pause(&mut self) -> bool {
        let began = *self.slice.get_or_insert_with(Instant::now);
        let pause = began.elapsed() > SLICE;
        if pause {
            self.slice = None;
        }
        pause
    }
}

impl Read for StatusPty {
    /// Read PTY output, passing its status reports on. Example: 40 bytes read -> the same 40;
    /// nothing there, or reading for over [`SLICE`] -> WouldBlock.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pause() {
            return Err(ErrorKind::WouldBlock.into());
        }
        let got = self
            .pty
            .reader()
            .read(buf)
            .inspect_err(|_| self.slice = None)?;
        if let Some(status) = &mut self.status {
            for signal in status.read(&buf[..got]) {
                let signal = match signal {
                    StatusSignal::Activity(activity) => PtySignal::Activity(activity),
                    StatusSignal::Children(working) => PtySignal::Children(working),
                    StatusSignal::Reply(text) => PtySignal::Terminal(PtyEvent::PtyWrite(text)),
                };
                let _ = self.tx.send((self.id, signal));
            }
        }
        Ok(got)
    }
}

impl EventedReadWrite for StatusPty {
    type Reader = Self;
    type Writer = <Pty as EventedReadWrite>::Writer;

    /// Register the PTY with the poller, e.g. at the event loop's start.
    ///
    /// # Safety
    /// As for [`Pty`]: the PTY must outlive its registration.
    unsafe fn register(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        // SAFETY: the caller's promise covers the PTY this value owns.
        unsafe { self.pty.register(poll, interest, mode) }
    }

    /// Change the PTY's poll interest, e.g. writable once input is queued.
    fn reregister(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        self.pty.reregister(poll, interest, mode)
    }

    /// Take the PTY off the poller, e.g. when the event loop ends.
    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.pty.deregister(poll)
    }

    /// The output side: this value, which reads the PTY.
    fn reader(&mut self) -> &mut Self::Reader {
        self
    }

    /// The input side, e.g. for typed bytes.
    fn writer(&mut self) -> &mut Self::Writer {
        self.pty.writer()
    }
}

impl EventedPty for StatusPty {
    /// The child's exit, once it happened, e.g. Some(Exited(Some(0))).
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.pty.next_child_event()
    }
}

impl OnResize for StatusPty {
    /// Resize the PTY, e.g. to 120x40.
    fn on_resize(&mut self, size: WindowSize) {
        self.pty.on_resize(size);
    }
}
