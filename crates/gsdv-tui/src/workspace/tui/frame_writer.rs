//! Writes finished frames to the outer terminal off the UI thread. A terminal that stops reading (a
//! stopped tmux server, a dead ssh link) blocks the write for as long as it likes, and the UI thread
//! also runs the NMK scheduler and answers the agents: it must not wait there.
//!
//! One write is under way at most and the next frame is drawn when it is done, so nothing queues
//! up: a terminal that reads again gets the newest screen, not the ones it missed.
use super::*;
use std::io::Write;

/// The only writer of the terminal while the TUI runs.
pub(super) struct FrameWriter {
    /// Runs the blocking writes.
    runtime: tokio::runtime::Handle,
    /// Reports each finished write as `AppEvent::TuiFrameWritten`.
    events: AppEventSender,
    /// The write under way; None when the terminal took everything so far.
    writing: Option<gsdv_core::task::BlockingHandle<()>>,
    /// Memory of the last finished write, for the next frame.
    spare: Vec<u8>,
    /// Busy while a write is under way, for the stall recorder.
    pulse: Arc<uiloop::Pulse>,
}

/// A finished write.
pub(in crate::workspace::app) struct FrameWritten {
    /// The written bytes; only their memory is used again.
    bytes: Vec<u8>,
    /// What the terminal said, e.g. Err(EIO) once it is gone.
    result: std::io::Result<()>,
}

impl FrameWriter {
    /// A writer with nothing under way. Example: new(runtime, events) -> `is_writing()` false.
    pub(super) fn new(runtime: tokio::runtime::Handle, events: AppEventSender) -> Self {
        Self {
            runtime,
            events,
            writing: None,
            spare: Vec::new(),
            pulse: Arc::default(),
        }
    }

    /// Whether the terminal still takes the last frame: no other one can be written now.
    /// Example: right after `write` -> true; after its `TuiFrameWritten` was handled -> false.
    pub(super) fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    /// The heartbeat of the write under way. Example: tmux stopped 6 s ago -> busy for 6 s.
    pub(super) fn pulse(&self) -> Arc<uiloop::Pulse> {
        self.pulse.clone()
    }

    /// An empty buffer to fill for `write`. Example: after a 40 kB frame -> empty, 40 kB capacity.
    pub(super) fn buffer(&mut self) -> Vec<u8> {
        let mut buffer = std::mem::take(&mut self.spare);
        buffer.clear();
        buffer
    }

    /// Start writing `bytes`; only when no write is under way. Example: a frame -> written in the
    /// background, then one `TuiFrameWritten`.
    pub(super) fn write(&mut self, bytes: Vec<u8>) {
        debug_assert!(!self.is_writing(), "frames would mix on the terminal");
        let (events, pulse) = (self.events.clone(), self.pulse.clone());
        let write = move || {
            let started = Instant::now();
            pulse.begin(&"write to the terminal", started);
            let mut out = std::io::stdout().lock();
            let result = out.write_all(&bytes).and_then(|()| out.flush());
            pulse.idle();
            crate::workspace::perf_log::duration_us("tui.frame.write_us", started.elapsed());
            let _ = events.send(AppEvent::TuiFrameWritten(FrameWritten { bytes, result }));
        };
        self.writing = Some(gsdv_core::task::spawn_blocking_on(&self.runtime, write));
    }

    /// Take a finished write back; its error ends the TUI. Example: Ok -> `is_writing()` false.
    pub(super) fn written(&mut self, written: FrameWritten) -> std::io::Result<()> {
        self.writing = None;
        self.spare = written.bytes;
        written.result
    }

    /// Wait for the write under way, when quitting: the bytes that restore the terminal must come
    /// after it. Example: nothing under way -> returns at once.
    pub(super) fn finish(&mut self) {
        if let Some(writing) = self.writing.take() {
            let _ = self.runtime.block_on(writing);
        }
    }
}
