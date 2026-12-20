//! The stall check: gather what the runtime knows ([`StallFacts`]), let
//! [`crate::nmk_stall::detect`] decide, and keep `NmkState::stalls` (its only writer) and the
//! journal in step. Runs on every probe tick and right after a breaker trip.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::NmkRole;
use crate::nmk_stall::{StallCause, StallFacts};
use serde_json::json;

impl WorkspaceRuntime {
    /// Recompute the stalls of workspace `index`; a change is journaled and repainted.
    /// Example: m1 tripped twice with 6 amends waiting -> stalls [m1 Breaker 6/5], journal
    /// `stall`; m1 restarted by the user -> stalls [], journal `stall` with an empty list.
    pub(super) fn nmk_check_stalls(&mut self, index: usize) {
        let Some(facts) = self.nmk_stall_facts(index) else {
            return;
        };
        let state = &self.slots[index].data.nmk;
        let stalls = crate::nmk_stall::detect(state, &facts, &state.stalls);
        if stalls == state.stalls {
            return;
        }
        let path = self.slots[index].data.path.clone();
        nmk_journal::record(&path, NmkEvent::Stall, json!({"stalls": stalls}));
        self.slots[index].data.nmk.stalls = stalls;
        self.mark_render_dirty();
    }

    /// What the runtime knows about workspace `index` for the stall rule, and the quiet clock
    /// (written only here). None without an NMK view. Example: m1 unhealthy with 6 waiting
    /// entries -> halted [("m1", "M1", Breaker(…))], mails {"m1": 6}.
    fn nmk_stall_facts(&mut self, index: usize) -> Option<StallFacts> {
        let now = crate::file_sink::now_ms();
        let paused = *self.workspace_store_paused.borrow();
        let ws = &self.slots[index].data;
        let state = &ws.nmk;
        let view = self.nmk_view(&ws.path)?;
        let mails: BTreeMap<String, usize> = view
            .mailboxes
            .iter()
            .map(|(id, mailbox)| (id.clone(), mailbox.waiting()))
            .filter(|(_, count)| *count > 0)
            .collect();
        let running = |id: &str| self.nmk_host_running(index, id);
        let label = |id: &str| {
            match NmkRole::of(id) {
                Some(NmkRole::M) => state.managers.get(id).cloned(),
                Some(NmkRole::K) => state.workers.get(id).map(|k| k.label.clone()),
                _ => view
                    .requirements
                    .iter()
                    .find(|node| node.id == id)
                    .map(|node| node.label.clone()),
            }
            .unwrap_or_else(|| id.to_owned())
        };
        let status = |id: &str| {
            view.statuses
                .get(id)
                .cloned()
                .unwrap_or_else(|| "not running".to_owned())
        };
        // Agents gsdv does not run and will not start by itself.
        let mut halted = Vec::new();
        let agents = state
            .managers
            .keys()
            .chain(state.workers.keys())
            .chain(view.start_failed.iter());
        for id in agents {
            let cause = if let Some(reason) = state.unhealthy.get(id) {
                Some(StallCause::Breaker(reason.clone()))
            } else if NmkRole::of(id) == Some(NmkRole::N) {
                // An N whose start failed is not started to prepare again until the user opens it.
                Some(StallCause::NotRunning(status(id)))
            } else if running(id) {
                // A process the provider holds at a dialog never takes its mail; one whose turns
                // the provider keeps failing is retried, but the user hears it.
                // Only while gsdv backs off: a re-delivery under way may well succeed.
                let failing = view.mailboxes.get(id).is_some_and(|mailbox| {
                    mailbox.provider_failures >= crate::nmk_stall::PROVIDER_STALL
                        && mailbox.retry_at.is_some_and(|at| Instant::now() < at)
                });
                if view
                    .live
                    .get(id)
                    .is_some_and(|live| live.stalled && mails.contains_key(id))
                {
                    Some(StallCause::NotRunning(
                        "the provider did not connect (a dialog?)".into(),
                    ))
                } else if failing {
                    Some(StallCause::Provider(status(id)))
                } else {
                    None
                }
            } else {
                // Down by the user's Stop or for a reason that ends by itself: not a stall.
                let waits = state.agent_config(id).stopped
                    || view.awaiting_tree(id)
                    || !view.git_ready
                    // M and its Ks wait for the user's answer to the lease question.
                    || (NmkRole::of(id) != Some(NmkRole::N) && !state.lease_gate.passed())
                    || state.environment_pause.is_some()
                    || paused;
                match NmkRole::of(id) {
                    _ if waits => None,
                    Some(NmkRole::K) => {
                        let parked = state.workers.get(id).is_some_and(|k| k.parked);
                        // Its active change waits on nobody but this K: no hold, no gate, no
                        // question to M.
                        let open = state
                            .active_assignment(id)
                            .and_then(|change| Some((change, state.changes.get(change)?)))
                            .is_some_and(|(change_id, change)| {
                                !change.worker_waits(id)
                                    && !state.manager_questions.values().any(|question| {
                                        question.worker == *id
                                            && question.change_id == change_id
                                            && question.answer.is_none()
                                    })
                            });
                        let mail = mails.contains_key(id);
                        if state.worktrees.contains_key(id) && !parked {
                            // Its process is gone while work or mail waits for it.
                            (mail || open).then(|| StallCause::NotRunning(status(id)))
                        } else {
                            // Without a tree (or parked) nothing starts it: its open change, or
                            // mail a held K would not wait for, waits for nobody.
                            // A K with no change is not stuck: its notes wait until it gets work.
                            let mail = mail
                                && state.active_assignment(id).is_some()
                                && !crate::nmk_scheduler::worker_held(state, id.as_str());
                            (mail || open).then(|| {
                                StallCause::Unattended(
                                    if parked {
                                        "parked"
                                    } else {
                                        "gave up its worktree; nothing brings it back"
                                    }
                                    .to_owned(),
                                )
                            })
                        }
                    }
                    // An M takes its mail once started (mail starts it).
                    _ => mails
                        .contains_key(id)
                        .then(|| StallCause::NotRunning(status(id))),
                }
            };
            if let Some(cause) = cause {
                halted.push((id.clone(), label(id), cause));
            }
        }
        let stopped = |id: &str| halted.iter().any(|(agent, _, _)| agent == id);
        // Anything that moves by itself, or waits for the user or an N, is not a standstill.
        let moving = view
            .live
            .iter()
            .any(|(id, live)| live.busy || (!live.registered && !live.stalled && running(id)))
            || view.mailboxes.iter().any(|(id, mailbox)| {
                (mailbox.has_pending() && !stopped(id))
                    || mailbox.in_flight
                    || mailbox.checking
                    || mailbox.retry_at.is_some()
            })
            || !view.merging.is_empty()
            || !view.verifies_live.is_empty()
            || !view.worktree_pending.is_empty()
            || !view.worktree_queue.is_empty()
            || !view.continuing.is_empty()
            || !view.lane_retry_at.is_empty()
            || !view.fetching.is_empty()
            || view.probing
            || view.git_checking
            || view.startup.is_some()
            || view.halting.is_some()
            || !state.land_queue.is_empty()
            || state.environment_pause.is_some()
            || paused
            || crate::nmk_replies::inbox(state).next().is_some();
        let still = !moving && crate::nmk_stall::open_work(state);
        let view = self.slots[index].nmk.get_or_insert_default();
        view.quiet_since = if still {
            Some(view.quiet_since.unwrap_or(now))
        } else {
            None
        };
        let quiet_ms = view
            .quiet_since
            .map_or(0, |since| now.saturating_sub(since));
        Some(StallFacts {
            halted,
            mails,
            moving,
            quiet_ms,
            now,
        })
    }
}
