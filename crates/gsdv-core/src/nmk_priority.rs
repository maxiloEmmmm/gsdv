//! Scheduling priority of open changes, the one order every NMK queue uses (the central dispatch
//! queue, each K's queue, the worktree queue, the turn budget): a change others wait on runs
//! before one nobody waits on, then the longer chain behind it, then the older change.
//!
//! Pure: the runtime gathers who waits on whom (`前置` References and the targets of holds)
//! and this module ranks.
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// How urgent an open change is; a greater value runs first (fields compare in order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Priority {
    /// Open changes that wait on this one, directly or through others, e.g. 3.
    pub dependents: usize,
    /// Longest chain of open changes waiting behind it (its critical-path position), e.g. 2
    /// when c9 waits on c7 and c11 waits on c9.
    pub depth: usize,
    /// Age: the change's serial reversed, so c3 ranks before c9.
    pub age: Reverse<u64>,
}

impl Priority {
    /// Whether some open change waits on this one. Example: dependents 1 -> true.
    pub fn blocks_others(&self) -> bool {
        self.dependents > 0
    }
}

/// Rank every change of `waits` (change -> the open changes it waits on, both sides open).
/// Changes only waited on get a rank too; a cycle never loops (its members count each other).
/// Example: {c9: {c7}, c11: {c9}, c4: {}} -> c7 {2, 2}, c9 {1, 1}, c11 {0, 0}, c4 {0, 0}.
pub fn rank(waits: &BTreeMap<String, BTreeSet<String>>) -> BTreeMap<String, Priority> {
    // Who waits on each change, the reverse of `waits`.
    let mut waiters: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (change, targets) in waits {
        waiters.entry(change).or_default();
        for target in targets {
            waiters.entry(target).or_default().insert(change);
        }
    }
    let mut depths: BTreeMap<&str, usize> = BTreeMap::new();
    waiters
        .keys()
        .map(|&change| {
            let priority = Priority {
                dependents: reach(&waiters, change),
                depth: depth(&waiters, change, &mut depths, &mut BTreeSet::new()),
                age: Reverse(crate::nmk_scheduler::serial(change)),
            };
            (change.to_owned(), priority)
        })
        .collect()
}

/// Changes that wait on `change` through any chain, itself excluded.
/// Example: c7 <- c9 <- c11 -> 2.
fn reach(waiters: &BTreeMap<&str, BTreeSet<&str>>, change: &str) -> usize {
    let mut seen = BTreeSet::from([change]);
    let mut stack = vec![change];
    while let Some(current) = stack.pop() {
        for &next in waiters.get(current).into_iter().flatten() {
            if seen.insert(next) {
                stack.push(next);
            }
        }
    }
    seen.len() - 1
}

/// Longest chain of waiters behind `change`, memoized; a change met again on the current path
/// (a cycle) counts 0. Example: c7 <- c9 <- c11 -> 2.
fn depth<'a>(
    waiters: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    change: &'a str,
    memo: &mut BTreeMap<&'a str, usize>,
    path: &mut BTreeSet<&'a str>,
) -> usize {
    if let Some(&known) = memo.get(change) {
        return known;
    }
    if !path.insert(change) {
        return 0;
    }
    let longest = waiters
        .get(change)
        .into_iter()
        .flatten()
        .map(|&next| 1 + depth(waiters, next, memo, path))
        .max()
        .unwrap_or(0);
    path.remove(change);
    memo.insert(change, longest);
    longest
}
