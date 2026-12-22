//! What stretch of time a timeline shows ([`Window`]: zoom and pan, each front end's own state)
//! and where a time stands on it ([`Axis`]), in the front end's unit (cells or points).
use chrono::{DateTime, Local, TimeZone, Timelike};

/// Milliseconds of one minute.
const MINUTE: u64 = 60_000;

/// The zoom steps with their labels: how much past shows, e.g. 2 h.
const SPANS: [(u64, &str); 5] = [
    (30 * MINUTE, "30m"),
    (120 * MINUTE, "2h"),
    (480 * MINUTE, "8h"),
    (1440 * MINUTE, "24h"),
    (7 * 1440 * MINUTE, "7d"),
];

/// Distances between two times on the axis, e.g. 15 min; the first that leaves room is taken.
const STEPS: [u64; 13] = [
    MINUTE,
    5 * MINUTE,
    10 * MINUTE,
    15 * MINUTE,
    30 * MINUTE,
    60 * MINUTE,
    120 * MINUTE,
    180 * MINUTE,
    360 * MINUTE,
    720 * MINUTE,
    1440 * MINUTE,
    2 * 1440 * MINUTE,
    7 * 1440 * MINUTE,
];

/// Share of the plot right of now, for what comes next and what is wanted, e.g. 40 %.
const AHEAD: f64 = 0.4;

/// The stretch shown: the last 2 hours at first. Example: {zoom: 2, back: 0} -> the last 8 h.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// Index of the zoom step in [`SPANS`], e.g. 1 for 2 h.
    zoom: usize,
    /// How far back the now line's place is moved, in ms; 0 follows now.
    back: u64,
}

impl Default for Window {
    /// The last 2 hours, following now.
    fn default() -> Self {
        Self { zoom: 1, back: 0 }
    }
}

impl Window {
    /// Its zoom step's label, e.g. "2h".
    pub fn label(self) -> &'static str {
        SPANS[self.zoom].1
    }

    /// How much past it shows, in ms, e.g. 7_200_000.
    pub fn span(self) -> u64 {
        SPANS[self.zoom].0
    }

    /// Whether it follows now, e.g. after a pan back -> false.
    pub fn live(self) -> bool {
        self.back == 0
    }

    /// One zoom step out (more time) or in. Example: 2h, out -> 8h; 7d, out -> 7d.
    pub fn zoom(&mut self, out: bool) {
        self.zoom = if out {
            (self.zoom + 1).min(SPANS.len() - 1)
        } else {
            self.zoom.saturating_sub(1)
        };
    }

    /// Move `by` ms back in time (negative: forward), at most until `oldest` stands at the now
    /// line's place and never past now. Example: back 0, pan(-5 min) -> 0.
    pub fn pan(&mut self, by: i64, now: u64, oldest: u64) {
        self.back = self
            .back
            .saturating_add_signed(by)
            .min(now.saturating_sub(oldest));
    }

    /// Back to now.
    pub fn follow(&mut self) {
        self.back = 0;
    }

    /// The axis over a plot `width` units wide starting at `left`. Example: (0, 100, now) of the
    /// default window -> now at 60, 2 h ago at 0.
    pub fn axis(self, left: f64, width: f64, now: u64) -> Axis {
        let past = (width * (1.0 - AHEAD)).max(1.0);
        Axis {
            left,
            width,
            per_ms: past / self.span() as f64,
            now,
            now_x: left + past + self.back as f64 * past / self.span() as f64,
        }
    }
}

/// Where times stand on a plot, e.g. now at x 60, one minute 0.5 wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    /// Left edge of the plot.
    pub left: f64,
    /// Width of the plot.
    pub width: f64,
    /// Units of one millisecond.
    pub per_ms: f64,
    /// Unix ms of now.
    pub now: u64,
    /// Where now stands; right of the plot after a pan back.
    pub now_x: f64,
}

impl Axis {
    /// Where time `at` stands, also outside the plot. Example: now -> [`Self::now_x`].
    pub fn x(&self, at: u64) -> f64 {
        self.now_x - (self.now as f64 - at as f64) * self.per_ms
    }

    /// The time at `x`. Example: [`Self::now_x`] -> now.
    fn at(&self, x: f64) -> u64 {
        (self.now as f64 + (x - self.now_x) / self.per_ms).max(0.0) as u64
    }

    /// The time at the plot's left edge, e.g. 2 h ago.
    pub fn from(&self) -> u64 {
        self.at(self.left)
    }

    /// Right edge of the plot, e.g. 100.
    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    /// The local times to write on the axis, at least `room` units apart, none after now.
    /// Example: 2 h in 60 cells with room 10 -> [("21:00", x), ("21:30", x), …]; midnights and
    /// steps of a day read as dates ("12-21").
    pub fn ticks(&self, room: f64) -> Vec<(String, f64)> {
        let step = STEPS
            .into_iter()
            .find(|step| *step as f64 * self.per_ms >= room)
            .unwrap_or(STEPS[STEPS.len() - 1]);
        let to = self.at(self.right()).min(self.now);
        let mut ticks = Vec::new();
        // Local midnight before the plot: steps count from it, so they fall on round times.
        let Some(mut at) = midnight(self.from()) else {
            return ticks;
        };
        while at <= to {
            if at >= self.from()
                && let Some(time) = local(at)
            {
                let day = step >= 1440 * MINUTE || (time.hour() == 0 && time.minute() == 0);
                let label = time.format(if day { "%m-%d" } else { "%H:%M" });
                ticks.push((label.to_string(), self.x(at)));
            }
            at += step;
        }
        ticks
    }

    /// How long until a bar that grows to now looks different, `unit` being the smallest change
    /// a front end draws (an eighth of a cell, a point): never under a second. Example: 2 h in 60
    /// cells, 1/8 -> 15 s.
    pub fn next_change(&self, unit: f64) -> std::time::Duration {
        let ms = (unit / self.per_ms).clamp(1_000.0, 30_000.0);
        std::time::Duration::from_millis(ms as u64)
    }
}

/// A Unix ms as local time, e.g. 1764633600123 -> 2025-12-02 08:00:00.123.
fn local(at: u64) -> Option<DateTime<Local>> {
    Local.timestamp_millis_opt(at as i64).single()
}

/// The local midnight before `at` in Unix ms, e.g. 21:57 -> 00:00 of that day.
fn midnight(at: u64) -> Option<u64> {
    let time = local(at)?;
    let today = u64::from(time.num_seconds_from_midnight()) * 1000 + at % 1000;
    Some(at.saturating_sub(today))
}

/// The clock of now as the now line shows it, e.g. "21:57".
pub fn clock(now: u64) -> String {
    local(now).map_or_else(String::new, |time| time.format("%H:%M").to_string())
}
