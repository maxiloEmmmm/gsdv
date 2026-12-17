//! Periodic NMK upkeep from the background probe: disk floor, idle parking, K queues, the
//! merge lane catch-all, retrying held mail and keeping the host awake while agents work.
use super::*;
use crate::nmk_guard::{self, TickReport, TickWatch};
use crate::nmk_journal::NmkEvent;
use crate::nmk_model::NmkRole;
use crate::nmk_scheduler;

/// Idle time before a K without work is parked, or an unneeded M or unopened N is stopped,
/// e.g. `GSDV_NMK_PARK_AFTER_SECS=60` -> 60 s.
fn park_after() -> Duration {
    Duration::from_secs(
        std::env::var("GSDV_NMK_PARK_AFTER_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(20 * 60),
    )
}
impl WorkspaceRuntime {
    /// Start the probe and the sleep guard once the agent socket is up.
    pub(super) fn start_nmk_guards(&mut self) {
        let tx = self.app_event_tx.clone();
        let watch = self.nmk_tick_watch.subscribe();
        crate::task::spawn_on(
            &self.background_runtime,
            nmk_guard::run_ticks(watch, move |report| tx(RuntimeEvent::Tick(report))),
        );
        crate::task::spawn_on(
            &self.background_runtime,
            nmk_guard::hold_awake(self.nmk_awake.subscribe()),
        );
        self.nmk_publish_tick_watch();
    }

    /// Tell the probe what to watch: every workspace whose NMK engine runs, whatever its view.
    /// Example: two engaged workspaces -> both paths.
    pub(super) fn nmk_publish_tick_watch(&self) {
        let watch = TickWatch {
            paths: self
                .slots
                .iter()
                .filter(|slot| {
                    slot.nmk.as_ref().map(WorkspaceNodes::engine)
                        == Some(crate::workspace::nmk_entry::EngineStage::Ready)
                })
                .map(|slot| slot.data.path.clone())
                .collect(),
        };
        self.nmk_tick_watch.send_if_modified(|current| {
            let changed = *current != watch;
            *current = watch;
            changed
        });
    }

    /// Hold `caffeinate` while any NMK agent is busy, e.g. k2 turn running -> awake.
    pub(super) fn nmk_publish_awake(&self) {
        let busy = self
            .slots
            .iter()
            .filter_map(|slot| slot.nmk.as_ref())
            .any(|view| view.live.values().any(|live| live.busy));
        self.nmk_awake.send_if_modified(|current| {
            let changed = *current != busy;
            *current = busy;
            changed
        });
    }

    /// Apply one probe report. Example: 900 MB free with a 3 GB floor -> workspace paused.
    pub(super) fn nmk_tick(&mut self, report: TickReport) {
        let floor = nmk_guard::min_free_bytes();
        for (path, free) in report.free {
            let Some(free) = free.filter(|free| *free < floor) else {
                continue;
            };
            let Some(index) = self
                .slots
                .iter()
                .map(|slot| &slot.data)
                .position(|ws| ws.path == path)
            else {
                continue;
            };
            if self.slots[index].data.nmk.environment_pause.is_none() {
                let manager = self.nmk_pause_manager(index, None);
                let reason = format!(
                    "Free disk space {} MB is below the {} MB floor. Free space, then confirm in M.",
                    free / (1024 * 1024),
                    floor / (1024 * 1024)
                );
                self.pause_nmk_environment(
                    index,
                    &manager,
                    crate::nmk_model::DISK_GUARD_ACTOR,
                    &reason,
                    None,
                );
                self.push_toast(reason, ToastLevel::Error);
            }
        }
        // The reply list says how long each question has waited and how old each document
        // change is, in whole minutes: the tick that crosses a minute repaints it (stateless; a
        // late tick at worst skips one minute).
        let now = crate::file_sink::now_ms();
        let step = nmk_guard::tick_interval().as_millis() as u64;
        if now / 60_000 != now.saturating_sub(step) / 60_000
            && self.slots.iter().any(|slot| {
                crate::nmk_replies::questions(&slot.data.nmk)
                    .next()
                    .is_some()
                    || !slot.data.nmk.doc_changes.is_empty()
            })
        {
            self.mark_render_dirty();
        }
        for index in 0..self.slots.len() {
            let path = self.slots[index].data.path.clone();
            if self.nmk_view(&path).is_none() {
                continue;
            }
            // A halting agent whose provider never reported the turn end stops at its deadline.
            self.nmk_finish_halt(index, None);
            self.nmk_park_idle(index);
            self.nmk_stop_idle(index);
            // Catch-all for Ks queued on the worktree cap: a K can become free without a
            // merge (review verdict, reassignment), which frees its slot only here.
            self.nmk_drain_worktree_queue(index);
            // Catch-all for K queues (a K that went idle after delivering) and the lane (a
            // verdict or amend that changed what the trial worktree should hold). Held
            // landings and Suite runs wait for their N's continue, not for this tick.
            self.nmk_advance_all(index);
            self.nmk_run_merge(index);
            self.nmk_sweep_evidence(index);
            let waiting: Vec<String> = self
                .nmk_view(&path)
                .map(|view| {
                    view.mailboxes
                        .iter()
                        .filter(|(_, mailbox)| mailbox.has_pending())
                        .map(|(id, _)| id.clone())
                        .collect()
                })
                .unwrap_or_default();
            for agent in waiting {
                self.nmk_flush(&path, &agent);
            }
            // After everything above had its chance to move work: is anything stuck?
            self.nmk_check_stalls(index);
        }
    }

    /// Reclaim evidence seven days after a change lands or leaves the ledger.
    fn nmk_sweep_evidence(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        let Some(view) = slot.nmk.as_mut() else {
            return;
        };
        let workspace = &slot.data;
        if view
            .evidence_swept
            .is_some_and(|last| last.elapsed() < Duration::from_secs(3600))
        {
            return;
        }
        view.evidence_swept = Some(Instant::now());
        let Some(dir) = crate::nmk_worktree::workspace_dir(&workspace.path) else {
            return;
        };
        let before = crate::file_sink::now_ms().saturating_sub(7 * 24 * 60 * 60 * 1000);
        let expired: Vec<_> = workspace
            .nmk
            .changes
            .iter()
            .filter(|(id, change)| {
                crate::nmk_contract::safe_segment(id)
                    && change.accepted()
                    && change.landed_at.is_some_and(|landed| landed <= before)
                    && !workspace.nmk.landing(id)
            })
            .map(|(change, _)| change.clone())
            .collect();
        let known: BTreeSet<String> = workspace.nmk.changes.keys().cloned().collect();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut expired = expired;
            // Evidence of a change that left the ledger (withdrawn) also ages out after 7 days.
            if let Ok(mut entries) = tokio::fs::read_dir(dir.join("evidence")).await {
                let cutoff = std::time::SystemTime::now()
                    .checked_sub(Duration::from_secs(7 * 24 * 60 * 60))
                    .unwrap_or(std::time::UNIX_EPOCH);
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let old = entry
                        .metadata()
                        .await
                        .and_then(|meta| meta.modified())
                        .is_ok_and(|modified| modified < cutoff);
                    if old && !known.contains(&name) && crate::nmk_contract::safe_segment(&name) {
                        expired.push(name);
                    }
                }
            }
            for change in expired {
                let evidence = dir.join("evidence").join(&change);
                if let Err(error) = tokio::fs::remove_dir_all(evidence).await
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    log::warn!("NMK could not expire evidence for {change}: {error}");
                }
            }
        });
    }

    /// Park Ks idle past the limit, e.g. k3 idle 20 min with no work -> parked and tree removed.
    /// The idle clock is the node lifecycle's (launch, turn end; G5=a): a K idle for 30 min
    /// that just lost its work parks on this tick.
    fn nmk_park_idle(&mut self, index: usize) {
        let limit = park_after();
        let slot = &self.slots[index];
        let Some(view) = slot.nmk.as_ref() else {
            return;
        };
        let state = &slot.data.nmk;
        let idle: Vec<String> = view
            .idle_since
            .iter()
            .filter(|(id, since)| {
                since.elapsed() >= limit
                    && state.workers.get(*id).is_some_and(|k| !k.parked)
                    && view.live.get(*id).is_some_and(|live| !live.busy)
                    && view.mailboxes.get(*id).is_none_or(|m| !m.has_pending())
                    && nmk_scheduler::worker_free(state, id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for worker in idle {
            self.nmk_park(index, &worker);
        }
    }

    /// Stop live Ms and Ns nobody needs once idle past the park limit with an empty mailbox:
    /// every running session counts against the account's concurrency. An M goes when it has no
    /// open change and no K portrait is being built for it (reason "no open change"); an N goes
    /// when gsdv started it to prepare and the user never opened it (reason "idle"; a stalled N
    /// waits for the user). The session is kept: the next mail starts an M again, the next
    /// inbox item prepares an N again. Ks park on their own path ([`Self::nmk_park_idle`]).
    /// Example: m2 idle 20 min after its last change was accepted -> `stop {agent: m2, reason:
    /// "no open change"}`; n-…-p001 prepared, idle 20 min -> `stop {agent: n-…-p001, reason:
    /// "idle"}`; an N the user opened -> stays.
    fn nmk_stop_idle(&mut self, index: usize) {
        let limit = park_after();
        let slot = &self.slots[index];
        let Some(view) = slot.nmk.as_ref() else {
            return;
        };
        let state = &slot.data.nmk;
        let idle: Vec<(String, &'static str)> = view
            .live
            .iter()
            .filter(|(id, live)| {
                !live.busy
                    && view
                        .idle_since
                        .get(*id)
                        .is_some_and(|since| since.elapsed() >= limit)
                    && view.mailboxes.get(*id).is_none_or(|m| !m.has_pending())
            })
            .filter_map(|(id, live)| match NmkRole::of(id) {
                Some(NmkRole::M)
                    if state.managers.contains_key(id)
                        && !view.profiling.iter().any(|(manager, _)| manager == id)
                        && !nmk_scheduler::manager_has_open_work(state, id) =>
                {
                    Some((id.clone(), crate::nmk_journal::STOP_NO_OPEN_CHANGE))
                }
                Some(NmkRole::N) if !live.opened && !live.stalled => {
                    Some((id.clone(), crate::nmk_journal::STOP_IDLE))
                }
                _ => None,
            })
            .collect();
        for (agent, reason) in idle {
            self.stop_nmk_node_because(index, &agent, Some(reason));
        }
    }

    /// Stop and hide a K, keeping its ID and session for a later dispatch.
    /// Example: park k3 -> process stopped, worktree removed.
    pub(super) fn nmk_park(&mut self, index: usize, worker: &str) {
        let path = self.slots[index].data.path.clone();
        if let Some(k) = self.slots[index].data.nmk.workers.get_mut(worker) {
            k.parked = true;
        }
        if let Some(view) = self.nmk_view_mut(&path) {
            view.mailboxes.remove(worker);
            if view.selected.as_deref() == Some(worker) {
                view.selected = None;
            }
        }
        crate::nmk_journal::record(&path, NmkEvent::Park, serde_json::json!({"agent": worker}));
        self.stop_nmk_node(index, worker);
        // Test runners and servers it left behind (nohup, setsid) go with it.
        self.nmk_reap(index, Some(worker));
        self.nmk_remove_worktree(index, worker);
        self.mark_nmk_topology_dirty(index);
    }
}
