//! Bound the detached checkouts `--cmd` cases run in (one pool for the process).

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::{Mutex, OnceLock};
use tokio::sync::{Mutex as AsyncMutex, Notify};

/// Available run slots and their stable directory numbers.
struct Pool {
    /// Only the first queued run competes for a free number. Cancellation advances FIFO.
    queue: AsyncMutex<()>,
    /// Protect the limit and checked-out numbers as one admission decision.
    state: Mutex<Capacity>,
    /// Wake the queue head when a slot returns or the limit changes.
    changed: Notify,
}

/// Current capacity of the global run pool, e.g. a lower limit while three runs finish.
struct Capacity {
    /// Maximum admitted runs.
    limit: usize,
    /// Numbers already assigned to detached worktrees.
    in_use: BTreeSet<usize>,
}

/// Resolve the inherited setting once at startup, e.g. an absent environment override -> 3.
pub fn default_limit() -> usize {
    static DEFAULT: OnceLock<usize> = OnceLock::new();
    *DEFAULT.get_or_init(|| {
        std::env::var("GSDV_NMK_RUN_DIRS")
            .ok()
            .and_then(|value| value.parse::<NonZeroUsize>().ok())
            .map_or(3, NonZeroUsize::get)
    })
}

/// Return the process-wide pool shared by all workspaces, e.g. both use the same queue.
fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool {
        queue: AsyncMutex::new(()),
        state: Mutex::new(Capacity {
            limit: default_limit(),
            in_use: BTreeSet::new(),
        }),
        changed: Notify::new(),
    })
}

/// Apply saved concurrency to pending admissions, e.g. 3 -> 1 lets running checks finish.
pub(crate) fn set_limit(setting: Option<NonZeroUsize>) {
    let pool = pool();
    pool.state.lock().unwrap().limit = setting.map_or_else(default_limit, NonZeroUsize::get);
    pool.changed.notify_one();
}

/// A checked-out run directory number until the run completes.
pub struct Slot {
    /// Number used under the caller's workspace store.
    pub number: usize,
}

impl Drop for Slot {
    /// Return a number and wake the front waiter, e.g. r1 is now free.
    fn drop(&mut self) {
        let pool = pool();
        pool.state.lock().unwrap().in_use.remove(&self.number);
        pool.changed.notify_one();
    }
}

/// Reserve the lowest free directory in FIFO order, e.g. three parallel runs use r1 through r3.
pub async fn take() -> Slot {
    let pool = pool();
    let _front = pool.queue.lock().await;
    loop {
        {
            let mut state = pool.state.lock().unwrap();
            if state.in_use.len() < state.limit {
                let number = (1..)
                    .find(|n| !state.in_use.contains(n))
                    .expect("a slot is free");
                state.in_use.insert(number);
                return Slot { number };
            }
        }
        // notify_one retains its permit if a release races this call.
        pool.changed.notified().await;
    }
}
