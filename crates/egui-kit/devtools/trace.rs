//! Passive per-viewport repaint sampling. Only the socket task owns a recording.
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    io,
    num::NonZeroU32,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use egui::{Context, RepaintCause, Ui, ViewportId, mutex::Mutex, plugin::Plugin};
use serde_json::json;
use tokio::{net::TcpStream, time::timeout_at};

/// Measurements within one client's window. Example: two overlapping traces have separate totals.
struct Recording {
    /// Exclude passes after the deadline even if the socket task wakes late.
    deadline: Instant,
    /// Accumulated samples for each native viewport.
    viewports: BTreeMap<ViewportId, Viewport>,
}

/// Counts observed at the beginning of egui passes. Example: two layout passes can share one frame.
#[derive(Default)]
struct Viewport {
    /// Most recent egui frame number in the sampling interval.
    last_frame: Option<u64>,
    /// Distinct observed frames.
    frames: u64,
    /// All observed passes, including layout retries.
    passes: u64,
    /// Passes for which egui reported no request origin.
    unattributed: u64,
    /// Request counts by egui call site and optional human-readable reason.
    causes: HashMap<(&'static str, u32, Cow<'static, str>), u64>,
}

impl Viewport {
    /// Attribute one pass to its observed causes. Example: two requests at one line -> count 2.
    fn observe(&mut self, frame: u64, causes: &[RepaintCause]) {
        self.passes += 1;
        if self.last_frame.replace(frame) != Some(frame) {
            self.frames += 1;
        }
        if causes.is_empty() {
            self.unattributed += 1;
        }
        for cause in causes {
            *self
                .causes
                .entry((cause.file, cause.line, cause.reason.clone()))
                .or_default() += 1;
        }
    }

    /// Report the busiest request origins first. Example: root -> frames, passes and ranked sites.
    fn report(self, id: ViewportId) -> serde_json::Value {
        let mut causes: Vec<_> = self.causes.into_iter().collect();
        causes.sort_unstable_by(|(a, a_count), (b, b_count)| b_count.cmp(a_count).then(a.cmp(b)));
        let causes: Vec<_> = causes.into_iter().map(|((file, line, reason), requests)| {
            json!({ "file": file, "line": line, "reason": reason, "requests": requests })
        }).collect();
        let viewport = if id == ViewportId::ROOT {
            "root".to_owned()
        } else {
            format!("#{:016x}", id.0.value())
        };
        json!({ "viewport": viewport, "frames": self.frames, "passes": self.passes,
            "unattributed_passes": self.unattributed, "causes": causes })
    }
}

/// Samples only while a client owns a recording. Example: a stopped server releases its traces.
#[derive(Default)]
pub(super) struct Tracer {
    /// Weak handles avoid retaining cancelled clients in a window that never draws again.
    recordings: Vec<Weak<Mutex<Recording>>>,
}

impl Plugin for Tracer {
    /// Name the egui observer. Example: plugin list -> egui-kit repaint trace.
    fn debug_name(&self) -> &'static str {
        "egui-kit repaint trace"
    }

    /// Sample after egui has switched to the current viewport. Example: a discard adds a pass.
    fn on_begin_pass(&mut self, ui: &mut Ui) {
        if self.recordings.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut sample = None;
        self.recordings.retain(|entry| {
            let Some(entry) = entry.upgrade() else {
                return false;
            };
            let mut recording = entry.lock();
            if now >= recording.deadline {
                return false;
            }
            let (id, frame, causes) = sample.get_or_insert_with(|| {
                let ctx = ui.ctx();
                (
                    ctx.viewport_id(),
                    ctx.cumulative_frame_nr(),
                    ctx.repaint_causes(),
                )
            });
            recording
                .viewports
                .entry(*id)
                .or_default()
                .observe(*frame, causes);
            true
        });
    }
}

/// Measure between two socket-side timestamps. Example: an idle 5 s recording returns zero frames.
pub(super) async fn record(
    ctx: &Context,
    duration_ms: NonZeroU32,
    stream: &TcpStream,
) -> io::Result<Vec<u8>> {
    let plugin = ctx.plugin::<Tracer>();
    let (recording, deadline) = {
        let mut tracer = plugin.lock();
        let deadline = Instant::now() + Duration::from_millis(duration_ms.get().into());
        let recording = Arc::new(Mutex::new(Recording {
            deadline,
            viewports: BTreeMap::from([(ViewportId::ROOT, Viewport::default())]),
        }));
        tracer.recordings.retain(|entry| entry.strong_count() > 0);
        tracer.recordings.push(Arc::downgrade(&recording));
        (recording, deadline)
    };
    // The CLI leaves its write half open while waiting. A disconnect cancels long captures
    // immediately and returns a connection slot without requiring another egui pass.
    if let Ok(result) = timeout_at(deadline.into(), stream.peek(&mut [0])).await {
        return match result? {
            0 => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "trace client disconnected",
            )),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected one trace command per connection",
            )),
        };
    }
    // A pass may have begun just before the deadline. Let its callback finish
    // before reading the totals, even if the timer fired on another thread.
    let finished = Arc::downgrade(&recording);
    plugin
        .lock()
        .recordings
        .retain(|entry| !entry.ptr_eq(&finished));
    let viewports = std::mem::take(&mut recording.lock().viewports);
    let viewports: Vec<_> = viewports
        .into_iter()
        .map(|(id, view)| view.report(id))
        .collect();
    Ok(serde_json::to_vec(
        &json!({ "duration_ms": duration_ms, "viewports": viewports }),
    )?)
}
