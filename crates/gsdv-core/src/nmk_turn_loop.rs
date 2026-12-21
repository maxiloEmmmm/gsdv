//! The turn-loop rule of the repeat breaker, and its only owner: an agent loops when it runs
//! turns that bring nothing new in (no nudge, no user input) and do nothing new (no write
//! command it did not already send since its last input). Turns that each send new commands are
//! work, however many follow one input (M redispatching six amended changes one per turn).
//!
//! Pure bookkeeping per running process; the runtime feeds it the turn edges, the inputs and
//! the write commands, and marks the M when [`TurnLoop::turn_end`] says it loops (never stops it).
use std::collections::HashSet;

/// Idle turns in a row allowed before a loop is called, e.g. the 3rd one is a loop.
pub const MAX_REPEATS: u32 = 2;

/// How one turn ended, as the breaker judges it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnVerdict {
    /// The turn sent a write command it had not sent since its last input, e.g. a redispatch.
    Progress,
    /// Nothing new done, but not a loop yet: the turn read new input, or idle turns so far are
    /// within [`MAX_REPEATS`].
    Quiet,
    /// The given number of turns in a row brought nothing in and did nothing new: mark it.
    Loop(u32),
}

/// Turn bookkeeping of one agent process, e.g. m1's current generation.
#[derive(Debug, Default)]
pub struct TurnLoop {
    /// A nudge or user input was handed over since the last turn started.
    fed: bool,
    /// The current turn started with new input.
    turn_fed: bool,
    /// Fingerprints of write commands sent since the last turn that started with new input.
    seen: HashSet<u64>,
    /// The current turn sent a write command not in `seen` before.
    progressed: bool,
    /// Turns in a row that brought nothing in and did nothing new.
    idle_turns: u32,
}

impl TurnLoop {
    /// New input reached the agent (a nudge handed over, user input released).
    /// Example: input(); turn_start() -> that turn counts as fed.
    pub fn input(&mut self) {
        self.fed = true;
    }

    /// A write command arrived; `fingerprint` hashes the whole command. Example: dispatch c7
    /// plan 1 -> progress; the same dispatch again in a later turn -> nothing new.
    pub fn command(&mut self, fingerprint: u64) {
        if self.seen.insert(fingerprint) {
            self.progressed = true;
        }
    }

    /// A turn started: it takes the pending input, if any, and starts with nothing done.
    /// Example: digest, turn_start -> fed turn; a replayed turn after it -> unfed.
    pub fn turn_start(&mut self) {
        self.turn_fed = std::mem::take(&mut self.fed);
        if self.turn_fed {
            self.seen.clear();
        }
        self.progressed = false;
    }

    /// Judge the turn that just ended. Example: three unfed turns without a new command ->
    /// Quiet, Quiet, Loop(3); an unfed turn that redispatches -> Progress (count back to 0).
    pub fn turn_end(&mut self) -> TurnVerdict {
        let progressed = std::mem::take(&mut self.progressed);
        if progressed {
            self.idle_turns = 0;
            return TurnVerdict::Progress;
        }
        if self.turn_fed {
            self.idle_turns = 0;
            return TurnVerdict::Quiet;
        }
        self.idle_turns += 1;
        if self.idle_turns > MAX_REPEATS {
            TurnVerdict::Loop(self.idle_turns)
        } else {
            TurnVerdict::Quiet
        }
    }
}
