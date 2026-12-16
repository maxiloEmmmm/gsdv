//! Giving worktrees up (O-47): which K gives its tree to a K queued at the cap, the lease check
//! that keeps a K holding a project lease on its tree, and how a K that gave its tree up comes
//! back.
//!
//! One owner, the worktree queue: a K loses its tree to another K only through
//! [`WorkspaceRuntime::nmk_yield_worktree`] and gets it back only through the queue
//! (`nmk_prepare_worktree`), when something arrives for it.
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkRole, NmkYield, NmkYieldCause};
use crate::{nmk_journal, nmk_procs, nmk_scheduler};
use serde_json::json;

/// Idle time before a running K's tree may be taken for a queued K, e.g.
/// `GSDV_NMK_EVICT_IDLE_SECS=30` -> 30 s (default 120). A lease scan is trusted as long.
fn evict_idle() -> Duration {
    Duration::from_secs(
        std::env::var("GSDV_NMK_EVICT_IDLE_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(120),
    )
}

/// One look at the process table: which agents hold a project lease (a live `lease-hold` in
/// their process tree), e.g. {k2} at 10:02:11.
pub(super) struct LeaseScan {
    /// When the scan started; it says nothing about a K that went idle later.
    at: Instant,
    /// Agents holding a lease, e.g. {"k2"}.
    holders: BTreeSet<String>,
}

/// What the choice of a K to give its tree up found.
pub(super) enum Victim {
    /// This K gives its tree up.
    Take(String),
    /// The best candidate runs and nobody looked at its leases since it went idle: scan first.
    Scan,
    /// Nobody may give a tree up now.
    None,
}

/// Classes of Ks that may give their tree up, in rising priority: a K idle with open work, a
/// held K, a free K (the derived order makes `Free` the greatest).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// Open, unheld work, idle for at least the evict threshold (or not running).
    Idle,
    /// Every open assignment waits on a hold.
    Held,
    /// No open or queued work.
    Free,
}

/// What a K whose tree was taken back is told once gsdv rebuilt it from its branch (O-47).
/// Example: (Idle, "nmk/c21", "main") -> "Your worktree was taken back while you were idle: …
/// `wip (gsdv)` on `nmk/c21` … merged `main` …".
fn rebuild_note(cause: NmkYieldCause, branch: &str, target: &str) -> String {
    let when = match cause {
        NmkYieldCause::Held => "while you waited on a hold",
        NmkYieldCause::Idle => "while you were idle",
    };
    format!(
        "Your worktree was taken back {when}: gsdv gave it to a K that needed a slot. Uncommitted work, if any, is the commit `wip (gsdv)` on `{branch}`; gsdv rebuilt the tree from that branch and merged `{target}` (with what landed meanwhile) into it. Conflict markers, if any, come in a separate note."
    )
}

impl WorkspaceRuntime {
    /// Choose the K whose tree `worker` takes at the cap. Candidates: a free K (no open or queued
    /// work), a held K (every open assignment waits on a hold) and a K idle with open, unheld
    /// work. None may be busy, tripped by the repeat breaker (its tree stays for the user), have
    /// a result M or N is still ruling on (a return reuses the tree in place) or hold a project
    /// lease. A held or idle K must not be about to start a turn (mail waiting, a batch in flight
    /// or under its turn check, a digest handed over since it went idle). A running K must have
    /// idled for `GSDV_NMK_EVICT_IDLE_SECS`; a K not running (stopped by the user) counts as idle
    /// for ever. Free first, then held, then idle; within a class the longest idle.
    /// Example: k2 accepted and idle 5 min, k3 idle on c9 for 90 min -> k2; only k4 and k8 idle on
    /// open work, k8 longer, k8 runs `make lease-hold` -> k4.
    pub(super) fn nmk_worktree_victim(&self, index: usize, worker: &str) -> Victim {
        let state = &self.slots[index].data.nmk;
        let view = self.nmk_view(&self.slots[index].data.path);
        let min_idle = evict_idle();
        let mut candidates: Vec<((Class, Duration), &String, Option<Instant>)> = state
            .worktrees
            .keys()
            .filter(|id| {
                // A K the repeat breaker stopped keeps its tree for the user to look at.
                *id != worker
                    && view.is_none_or(|view| !view.worktree_pending.contains(*id))
                    && !nmk_scheduler::awaiting_verdict(state, id)
                    && !state.unhealthy.contains_key(*id)
            })
            .filter_map(|id| {
                let class = if nmk_scheduler::worker_free(state, id) {
                    Class::Free
                } else if nmk_scheduler::worker_held(state, id) {
                    Class::Held
                } else {
                    Class::Idle
                };
                // Not running: nothing to interrupt (Duration::MAX). Otherwise its idle time.
                let Some(live) = view.and_then(|view| view.live.get(id)) else {
                    return Some(((class, Duration::MAX), id, None));
                };
                if live.busy {
                    return None;
                }
                let since = *view.and_then(|view| view.idle_since.get(id))?;
                let mailbox = view.and_then(|view| view.mailboxes.get(id));
                let turn_ahead = mailbox.is_some_and(|mailbox| {
                    mailbox.has_pending() || mailbox.in_flight || mailbox.checking
                }) || live.delivered_at.is_some_and(|at| at >= since);
                let idle = since.elapsed();
                if (class != Class::Free && turn_ahead) || idle < min_idle {
                    return None;
                }
                Some(((class, idle), id, Some(since)))
            })
            .collect();
        candidates.sort_by(|a, b| b.0.cmp(&a.0));
        let scan = view.and_then(|view| view.lease_scan.as_ref());
        for (_, id, since) in candidates {
            // A K not running has no process tree left to hold a lease.
            let Some(since) = since else {
                return Victim::Take(id.clone());
            };
            // Only a scan started after it went idle, and not older than the threshold, counts.
            match scan.filter(|scan| scan.at >= since && scan.at.elapsed() < min_idle) {
                None => return Victim::Scan,
                Some(scan) if scan.holders.contains(id) => continue,
                Some(_) => return Victim::Take(id.clone()),
            }
        }
        Victim::None
    }

    /// Give `victim`'s tree to the queued K `taker`: its process tree is stopped, its uncommitted
    /// work committed as `wip (gsdv)` on its branch and the tree removed; it is neither parked
    /// nor stopped. A K with open work keeps the change it gave up (`yielded`) and is journaled
    /// `worktree_yield`; a free K is a plain eviction.
    /// Example: k8 idle on c21, k12 queued -> {"agent":"k8","change":"c21","for":"k12",
    /// "cause":"idle","idle_ms":5400000}.
    pub(super) fn nmk_yield_worktree(&mut self, index: usize, victim: &str, taker: &str) {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let change = state.active_assignment(victim).map(str::to_owned);
        let holds = nmk_scheduler::worker_holds(state, victim);
        let cause = match holds {
            Some(_) => NmkYieldCause::Held,
            None => NmkYieldCause::Idle,
        };
        if change.is_some() {
            let idle_ms = self
                .nmk_view(&path)
                .and_then(|view| view.idle_since.get(victim))
                .map(|since| since.elapsed().as_millis() as u64);
            nmk_journal::record(
                &path,
                NmkEvent::WorktreeYield,
                json!({"agent": victim, "change": change,
                    "waits": holds.map(|holds| nmk_scheduler::hold_subject(state, &holds)),
                    "for": taker, "cause": cause, "idle_ms": idle_ms}),
            );
        }
        if let Some(change) = change
            && let Some(k) = self.slots[index].data.nmk.workers.get_mut(victim)
        {
            k.yielded = Some(NmkYield { change, cause });
            self.mark_workspace_store_dirty();
        }
        self.nmk_remove_worktree(index, victim);
    }

    /// Put a K without a tree but with open, unheld work back in line for one, because something
    /// arrived for it (mail, the user's Start): the one way a K that gave its tree up returns
    /// (O-47). A parked, stopped, tripped or paused K stays down. True when it waits for its
    /// tree (queued or being prepared). Example: k8 gave c21's tree up, M tells it -> queued.
    pub(super) fn nmk_reclaim_worktree(&mut self, index: usize, worker: &str) -> bool {
        let state = &self.slots[index].data.nmk;
        let down = NmkRole::of(worker) != Some(NmkRole::K)
            || state.worktrees.contains_key(worker)
            || state.active_assignment(worker).is_none()
            || nmk_scheduler::worker_held(state, worker)
            || state.workers.get(worker).is_none_or(|k| k.parked)
            || state.unhealthy.contains_key(worker)
            || state.agent_config(worker).stopped
            || state.environment_pause.is_some();
        !down && self.nmk_prepare_worktree(index, worker)
    }

    /// A K's tree is installed: clear its `yielded` mark and, when the tree holds the change it
    /// gave up, tell it why it had none (see [`rebuild_note`]). Called after its start, so a
    /// resumed K reads its recovery summary first. Example: k8 rebuilt on c21 plan 0 (Idle) ->
    /// one entry "Your worktree was taken back while you were idle …" scoped to c21.
    pub(super) fn nmk_note_rebuilt(
        &mut self,
        index: usize,
        worker: &str,
        (change, plan): (&str, u64),
        branch: &str,
        target: &str,
    ) {
        let Some(k) = self.slots[index].data.nmk.workers.get_mut(worker) else {
            return;
        };
        let Some(yielded) = k.yielded.take() else {
            return;
        };
        self.mark_workspace_store_dirty();
        if yielded.change == change {
            let note = rebuild_note(yielded.cause, branch, target);
            // Each rebuild is news, even with the same words as an earlier one of this change.
            let entry = MailEntry {
                dedupe: false,
                ..MailEntry::new(Some((change, plan)), note)
            };
            self.nmk_notify(index, worker, None, entry);
        }
    }

    /// Look at the process table for lease holds in the background (one look at a time); the
    /// result moves the worktree queue. Example: k8 idle 2 min is the best candidate -> scan.
    pub(super) fn nmk_scan_leases(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
        if std::mem::replace(&mut view.lease_scanning, true) {
            return;
        }
        let prefix = nmk_procs::workspace_prefix(&path);
        let tx = self.app_event_tx.clone();
        let at = Instant::now();
        crate::task::spawn_on(&self.background_runtime, async move {
            let holders = nmk_procs::lease_holders(prefix).await;
            (tx)(RuntimeEvent::LeasesScanned(path, at, holders));
        });
    }

    /// Keep a lease scan and serve the worktree queue with it; holders that have a tree are
    /// journaled (`lease_holders`: they keep it). Example: {k8} -> k4 yields to the queued k12,
    /// k8 keeps its tree.
    pub(super) fn nmk_leases_scanned(
        &mut self,
        path: &Path,
        at: Instant,
        holders: BTreeSet<String>,
    ) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let trees = &self.slots[index].data.nmk.worktrees;
        let kept: Vec<&String> = holders
            .iter()
            .filter(|id| trees.contains_key(*id))
            .collect();
        if !kept.is_empty() {
            nmk_journal::record(path, NmkEvent::LeaseHolders, json!({"agents": kept}));
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        view.lease_scanning = false;
        view.lease_scan = Some(LeaseScan { at, holders });
        self.nmk_drain_worktree_queue(index);
    }
}
