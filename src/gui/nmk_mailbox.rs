//! Per-agent inbox: hold NMK events while the agent works and hand them over as one turn.
//!
//! The mailbox never talks to a provider. The app flushes it when the agent is idle,
//! and records delivered hashes in the ledger so a replay cannot wake the agent again.
use std::time::Instant;

/// Repeats allowed before the breaker trips, e.g. the 3rd repeat of one message trips.
pub(crate) const MAX_REPEATS: u32 = 2;

/// One event waiting for its recipient, e.g. "result c4 plan 1 from k2".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MailEntry {
    /// Content hash used for at-most-once delivery, e.g. xxh3("result c4 …").
    pub hash: u64,
    /// Change and plan the event belongs to; a newer plan or acceptance retires it.
    pub scope: Option<(String, u64)>,
    /// Digest line or block shown to the agent.
    pub text: String,
    /// False for recovery summaries, which legitimately repeat across restarts.
    pub dedupe: bool,
}

impl MailEntry {
    /// Build a deduplicated event, e.g. ("c4", 1, "result …") -> hash over scope and text.
    pub(crate) fn new(scope: Option<(&str, u64)>, text: String) -> Self {
        let key = match scope {
            Some((change, plan)) => format!("{change}\u{1f}{plan}\u{1f}{text}"),
            None => text.clone(),
        };
        Self {
            hash: xxhash_rust::xxh3::xxh3_64(key.as_bytes()),
            scope: scope.map(|(change, plan)| (change.to_owned(), plan)),
            text,
            dedupe: true,
        }
    }

    /// Build a recovery summary that is exempt from dedupe, e.g. one per gsdv restart.
    pub(crate) fn recovery(text: String) -> Self {
        Self {
            hash: 0,
            scope: None,
            text,
            dedupe: false,
        }
    }
}

/// What happened to a pushed entry, e.g. a replayed result -> Duplicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Push {
    /// Waiting for the next flush.
    Queued,
    /// Already pending or delivered; dropped without waking anyone.
    Duplicate,
    /// The same message came back more than [`MAX_REPEATS`] times.
    Tripped,
}

/// Inbox of one agent, e.g. m1 collects three results during a long turn.
#[derive(Debug, Default)]
pub(crate) struct Mailbox {
    /// Events in arrival order.
    pending: Vec<MailEntry>,
    /// Repeat counts per hash after the first delivery or queueing.
    repeats: std::collections::HashMap<u64, u32>,
    /// Arrival time of the oldest pending entry, for coalescing bursts.
    pub(crate) oldest: Option<Instant>,
    /// Consecutive failed provider handoffs of the current batch.
    pub(crate) failures: u32,
    /// A flush is in flight; new entries wait for its confirmation.
    pub(crate) in_flight: bool,
}

impl Mailbox {
    /// Queue an event unless it repeats, e.g. the same dispatch twice -> Duplicate, 4th time -> Tripped.
    pub(crate) fn push(&mut self, entry: MailEntry, delivered: bool) -> Push {
        if entry.dedupe && (delivered || self.pending.iter().any(|p| p.hash == entry.hash)) {
            let count = self.repeats.entry(entry.hash).or_default();
            *count += 1;
            return if *count > MAX_REPEATS {
                Push::Tripped
            } else {
                Push::Duplicate
            };
        }
        self.oldest.get_or_insert_with(Instant::now);
        self.pending.push(entry);
        Push::Queued
    }

    /// Put an undelivered batch back at the front, e.g. a provider timeout keeps order.
    pub(crate) fn requeue(&mut self, mut batch: Vec<MailEntry>) {
        batch.append(&mut self.pending);
        self.pending = batch;
        self.oldest.get_or_insert_with(Instant::now);
    }

    /// Take every entry still relevant, e.g. drop a c4 plan 0 result after plan 1 starts.
    pub(crate) fn take(&mut self, relevant: impl Fn(&MailEntry) -> bool) -> Vec<MailEntry> {
        self.oldest = None;
        std::mem::take(&mut self.pending)
            .into_iter()
            .filter(|entry| relevant(entry))
            .collect()
    }

    /// Whether an entry with this hash is already waiting, e.g. a queued delivery -> true.
    pub(crate) fn contains(&self, hash: u64) -> bool {
        self.pending.iter().any(|entry| entry.hash == hash)
    }

    /// Check for waiting work, e.g. an empty inbox -> false.
    pub(crate) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Forget everything, e.g. when a K is parked or the workspace pauses.
    pub(crate) fn clear(&mut self) {
        self.pending.clear();
        self.oldest = None;
        self.failures = 0;
        self.in_flight = false;
    }
}
