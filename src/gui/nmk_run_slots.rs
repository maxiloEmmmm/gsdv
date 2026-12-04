//! Bound detached Suite worktrees and coordinate their occupied resources.

use super::nmk_qa::Suite;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::{RwLock, Semaphore, SemaphorePermit};

/// Available Suite slots and their stable directory numbers.
struct Pool {
    /// FIFO admission independent of the Git worktree operations.
    permits: Semaphore,
    /// Numbers currently in use.
    in_use: Mutex<BTreeSet<usize>>,
}

/// A checked-out run directory number until the run and retry complete.
pub(crate) struct Slot {
    /// Number used under the caller's workspace store.
    pub number: usize,
    /// Owning pool for releasing the number.
    pool: &'static Pool,
    /// Admission held until the number is free again.
    _permit: SemaphorePermit<'static>,
}

impl Drop for Slot {
    /// Release a run number before another task can take its permit.
    fn drop(&mut self) {
        self.pool.in_use.lock().unwrap().remove(&self.number);
    }
}

/// Reserve one slot. Example: two permitted runs use r1 and r2.
pub(crate) async fn take() -> Slot {
    static POOL: OnceLock<Pool> = OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let limit = std::env::var("GSDV_NMK_RUN_DIRS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|max| *max > 0 && *max <= Semaphore::MAX_PERMITS)
            .unwrap_or(1);
        Pool {
            permits: Semaphore::new(limit),
            in_use: Mutex::new(BTreeSet::new()),
        }
    });
    let permit = pool.permits.acquire().await.expect("run slots stay open");
    let mut in_use = pool.in_use.lock().unwrap();
    let number = (1..)
        .find(|slot| !in_use.contains(slot))
        .expect("a reserved slot is free");
    in_use.insert(number);
    Slot {
        number,
        pool,
        _permit: permit,
    }
}

/// Keep local claims occupied for as long as the selected Suite runs.
pub(crate) enum Claim {
    /// Multiple shared holders may run together.
    Shared {
        /// Guard for this resource.
        _guard: tokio::sync::OwnedRwLockReadGuard<()>,
    },
    /// Exclusive holders block shared and exclusive contenders.
    Exclusive {
        /// Guard for this resource.
        _guard: tokio::sync::OwnedRwLockWriteGuard<()>,
    },
}

/// Claim resources in name order to prevent circular waits.
pub(crate) async fn claims(suite: &Suite) -> Vec<Claim> {
    static RESOURCES: Mutex<BTreeMap<String, Arc<RwLock<()>>>> = Mutex::new(BTreeMap::new());
    let mut unique = BTreeMap::new();
    for claim in &suite.resource_claims {
        let exclusive = claim.mode == "exclusive";
        unique
            .entry(claim.resource.as_str())
            .and_modify(|held| *held |= exclusive)
            .or_insert(exclusive);
    }
    let locks: Vec<_> = {
        let mut resources = RESOURCES.lock().unwrap();
        resources.retain(|_, lock| Arc::strong_count(lock) > 1);
        unique
            .into_iter()
            .map(|(name, exclusive)| {
                let lock = resources.entry(name.to_owned()).or_default().clone();
                (lock, exclusive)
            })
            .collect()
    };
    let mut claims = Vec::with_capacity(locks.len());
    for (lock, exclusive) in locks {
        claims.push(if exclusive {
            Claim::Exclusive {
                _guard: lock.write_owned().await,
            }
        } else {
            Claim::Shared {
                _guard: lock.read_owned().await,
            }
        });
    }
    claims
}
