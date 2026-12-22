//! The PTY of an agent terminal with the Program Status reader on its output: what alacritty
//! reads passes through unchanged, reports go to the terminal runtime.
use crate::program_status::{ProgramStatus, StatusSignal};
use crate::pty_events::PtySignal;
use alacritty_terminal::event::{Event as PtyEvent, OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
use polling::{Event, PollMode, Poller};
use std::io::{self, Read};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;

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
        }
    }
}

impl Read for StatusPty {
    /// Read PTY output, passing its status reports on. Example: 40 bytes read -> the same 40.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let got = self.pty.reader().read(buf)?;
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
