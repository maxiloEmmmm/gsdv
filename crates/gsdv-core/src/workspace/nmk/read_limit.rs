//! The read limit of docs/nmk-v2.md §11: read commands per caller and K name per minute, so a
//! polling loop is refused while twenty K of one M, each with its own count, are not.
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Reads allowed per caller and K name in any [`WINDOW`], e.g. the 21st within a minute is
/// refused.
pub(super) const READS_PER_WINDOW: usize = 20;
/// The sliding window the limit counts in.
pub(super) const WINDOW: Duration = Duration::from_secs(60);

/// Recent reads per caller, e.g. "m1:k13" -> the instants of its reads in the last minute.
#[derive(Debug, Default)]
pub(super) struct ReadLimit {
    /// Read instants per caller name ("m1", "m1:k13"), oldest first, none older than WINDOW.
    recent: HashMap<String, VecDeque<Instant>>,
}

impl ReadLimit {
    /// Count one read of `who` at `now`, or say how long until it may read again.
    /// Example: the 20th read of "m1:k13" this minute -> Ok; the 21st -> Err(37 s) when the
    /// oldest is 23 s old; "m1:k14" -> Ok (its own count).
    pub(super) fn take(&mut self, who: &str, now: Instant) -> Result<(), Duration> {
        // Forget callers idle for a whole window, so the map stays as large as the active set.
        self.recent.retain(|_, reads| {
            while reads
                .front()
                .is_some_and(|at| now.duration_since(*at) >= WINDOW)
            {
                reads.pop_front();
            }
            !reads.is_empty()
        });
        let reads = self.recent.entry(who.to_owned()).or_default();
        if reads.len() >= READS_PER_WINDOW {
            let oldest = reads.front().copied().unwrap_or(now);
            return Err(WINDOW.saturating_sub(now.duration_since(oldest)));
        }
        reads.push_back(now);
        Ok(())
    }
}
