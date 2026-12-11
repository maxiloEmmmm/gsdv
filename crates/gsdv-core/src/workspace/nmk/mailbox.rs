//! Mailbox delivery: one digest per idle agent, at-most-once per message, and the repeat breaker.
use super::*;
use crate::nmk_digest;
use crate::nmk_journal;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::{MAX_REPEATS, MailEntry, Push, cancel_withdrawn};
use crate::nmk_model::NmkRole;
use crate::nmk_scheduler;
use serde_json::json;

/// Delay that lets a burst of events (several K results) land in the same digest.
const COALESCE: Duration = Duration::from_millis(300);

/// After handing over a digest, treat the agent as busy until its turn becomes visible.
const SETTLE: Duration = Duration::from_secs(2);

/// First wait before re-delivering after a provider failure; doubles per failure up to
/// [`RETRY_MAX`]. Example: 30 s, 60 s, 120 s, … 600 s.
const RETRY_BASE: Duration = Duration::from_secs(30);

/// First words of the note that comes with a re-delivery after a provider failure.
const PROVIDER_NOTE: &str = "上一轮被 provider 中断";

/// Longest wait between two re-deliveries after provider failures.
const RETRY_MAX: Duration = Duration::from_secs(600);

/// Backoff after `failures` consecutive provider failures, e.g. `GSDV_NMK_PROVIDER_RETRY_SECS=1`
/// in E2E -> 1 s, 2 s, 4 s; default 30 s, 60 s, … capped at 10 min.
fn retry_delay(failures: u32) -> Duration {
    let base = std::env::var("GSDV_NMK_PROVIDER_RETRY_SECS")
        .ok()
        .and_then(|secs| secs.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map(Duration::from_secs)
        .unwrap_or(RETRY_BASE);
    base.saturating_mul(1 << failures.saturating_sub(1).min(16))
        .min(RETRY_MAX.max(base))
}
impl WorkspaceRuntime {
    /// Add a mention to `agent`'s next digest without waking or starting it.
    /// Example: m1 hears about an N's dirty paths with its next real event.
    pub(super) fn nmk_mention(&mut self, index: usize, agent: &str, text: String) {
        let path = self.slots[index].data.path.clone();
        let entry = MailEntry::mention(text);
        let delivered = self.slots[index].data.nmk.was_delivered(agent, entry.hash);
        nmk_journal::record(
            &path,
            NmkEvent::Mail,
            json!({"agent": agent, "hash": format!("{:016x}", entry.hash), "mention": true,
                "head": entry.text.lines().next().unwrap_or_default()}),
        );
        // A repeated mention is simply dropped; it never trips the breaker of anyone.
        let _ = self.slots[index]
            .nmk
            .get_or_insert_default()
            .mailboxes
            .entry(agent.to_owned())
            .or_default()
            .push(entry, delivered);
    }

    /// Queue an event for `agent` and wake it when idle. `from` is the agent whose command
    /// produced the event, blamed when the same event repeats. Example: m1 dispatch -> k2 entry.
    pub(super) fn nmk_notify(
        &mut self,
        index: usize,
        agent: &str,
        from: Option<&str>,
        entry: MailEntry,
    ) {
        let path = self.slots[index].data.path.clone();
        let live = self.nmk_host_running(index, agent);
        if NmkRole::of(agent) == Some(NmkRole::N) && !live {
            // An unopened N reads pending decisions and reviews from its startup prompt.
            return;
        }
        let delivered = entry.dedupe
            && (self.slots[index].data.nmk.was_delivered(agent, entry.hash)
                || self
                    .nmk_view(&path)
                    .and_then(|view| view.mailboxes.get(agent))
                    .is_some_and(|mailbox| mailbox.unconfirmed_contains(entry.hash)));
        nmk_journal::record(
            &path,
            NmkEvent::Mail,
            json!({"agent": agent, "from": from, "hash": format!("{:016x}", entry.hash),
                "change": entry.scope.as_ref().map(|(change, _)| change),
                "head": entry.text.lines().next().unwrap_or_default()}),
        );
        let view = self.slots[index].nmk.get_or_insert_default();
        match view
            .mailboxes
            .entry(agent.to_owned())
            .or_default()
            .push(entry, delivered)
        {
            Push::Queued => {}
            Push::Duplicate => return,
            Push::Tripped => {
                let culprit = from.unwrap_or(agent).to_owned();
                self.nmk_trip_breaker(
                    index,
                    &culprit,
                    &format!("the same message to {agent} repeated more than {MAX_REPEATS} times"),
                );
                return;
            }
        }
        let pending_tree = view.awaiting_tree(agent);
        // M and K start after the git check (which then starts them); N right away. A K
        // without a tree keeps its mail until its next assignment brings one.
        let checking = !view.git_ready && NmkRole::of(agent) != Some(NmkRole::N);
        let state = &self.slots[index].data.nmk;
        let unhealthy = state.unhealthy.contains_key(agent);
        let treeless =
            NmkRole::of(agent) == Some(NmkRole::K) && !state.worktrees.contains_key(agent);
        if !live
            && !pending_tree
            && !checking
            && !unhealthy
            && !treeless
            && let Err(error) = self.start_nmk_node(index, agent)
        {
            self.slots[index]
                .nmk
                .get_or_insert_default()
                .statuses
                .insert(agent.to_owned(), error.clone());
            self.push_toast(format!("{agent}: {error}"), ToastLevel::Error);
        }
        self.nmk_schedule_flush(&path, agent);
    }

    /// Ask for one delayed flush per agent, e.g. three results within 300 ms -> one digest.
    pub(super) fn nmk_schedule_flush(&mut self, path: &Path, agent: &str) {
        let Some(view) = self.nmk_view_entry(path) else {
            return;
        };
        if !view.flush_scheduled.insert(agent.to_owned()) {
            return;
        }
        let tx = self.app_event_tx.clone();
        let path = path.to_owned();
        let agent = agent.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(COALESCE).await;
            (tx)(RuntimeEvent::Flush(path, agent));
        });
    }

    /// Hand all relevant pending entries to an idle, registered agent as one turn.
    /// Example: m1 idle with 3 entries -> "[NMK digest for m1 · 3 events]" + ledger delta.
    pub(super) fn nmk_flush(&mut self, path: &Path, agent: &str) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if let Some(view) = self.nmk_view_mut(path) {
            view.flush_scheduled.remove(agent);
        }
        // A pause holds M and K mail; an N keeps talking to the user and hears about it.
        if *self.workspace_store_paused.borrow()
            || (self.slots[index].data.nmk.environment_pause.is_some()
                && NmkRole::of(agent) != Some(NmkRole::N))
            || self.slots[index].data.nmk.unhealthy.contains_key(agent)
        {
            return;
        }
        let slot = &mut self.slots[index];
        let Some(view) = slot.nmk.as_mut() else {
            return;
        };
        let state = &slot.data.nmk;
        let role = if state.managers.contains_key(agent) {
            NmkRole::M
        } else if state.workers.contains_key(agent) {
            NmkRole::K
        } else {
            NmkRole::N
        };
        // A K waits for its tree; an M waits for the portrait of a submit it is about to get.
        let pending_tree = view.awaiting_tree(agent) || view.awaiting_profile(agent);
        let Some(live) = view.live.get(agent) else {
            return;
        };
        let settling = live.delivered_at.is_some_and(|at| at.elapsed() < SETTLE);
        let Some(mailbox) = view.mailboxes.get_mut(agent) else {
            return;
        };
        // A batch whose turn may have failed waits for that verdict; a provider failure waits
        // for its backoff (the timer flushes again).
        let checking = mailbox.checking && !mailbox.unconfirmed.is_empty();
        let backing_off = mailbox.retry_at.is_some_and(|at| Instant::now() < at);
        if !live.registered
            || live.busy
            || settling
            || mailbox.in_flight
            || checking
            || backing_off
            || pending_tree
            || !mailbox.has_pending()
        {
            return;
        }
        // A submit permission withdrawn before its N saw it (O-62: started, stopped before the
        // first digest, started again): only the withdrawal note goes out, not the permission.
        let revoked = state
            .submit_revocation(agent)
            .map(|revocation| MailEntry::development_request(agent, &revocation.grant).hash);
        // Old-plan and accepted-change events are dropped here without waking anyone.
        let entries = mailbox.take(|entry| match &entry.scope {
            Some((change, plan)) => nmk_scheduler::scope_current(state, change, *plan),
            None => Some(entry.hash) != revoked,
        });
        // A question withdrawn before the recipient saw it is dropped with its withdrawal.
        let (entries, cancelled) = cancel_withdrawn(entries);
        if !cancelled.is_empty() {
            nmk_journal::record(
                path,
                NmkEvent::Cancelled,
                json!({"agent": agent, "decisions": cancelled}),
            );
        }
        if entries.is_empty() {
            return;
        }
        let (ledger, notes) = if role == NmkRole::M {
            let current = nmk_digest::manager_lines(state, agent);
            let previous = view.digest_lines.insert(agent.to_owned(), current.clone());
            let ledger = if view.summary_pending.remove(agent) {
                Vec::new()
            } else {
                nmk_digest::delta(&previous.unwrap_or_default(), &current)
            };
            let seen = state.digest_seen.get(agent).copied().unwrap_or(0);
            let notes: Vec<String> = state
                .log
                .iter()
                .filter(|note| note.seq > seen)
                .filter(|note| {
                    state
                        .workers
                        .get(&note.to)
                        .is_some_and(|k| k.manager == agent)
                })
                .map(|note| format!("{} -> {}: {}", note.from, note.to, note.text))
                .collect();
            (ledger, notes)
        } else {
            (Vec::new(), Vec::new())
        };
        let granted = role == NmkRole::N && state.submit_grant(agent).is_some();
        let text = nmk_digest::digest(agent, role, &entries, &ledger, &notes, granted);
        let live = view.live.get_mut(agent).unwrap();
        let receipt = match live.delivery.send(text) {
            Ok(receipt) => receipt,
            Err(error) => {
                view.mailboxes.get_mut(agent).unwrap().requeue(entries);
                view.statuses.insert(agent.to_owned(), error);
                return;
            }
        };
        live.delivered_at = Some(Instant::now());
        live.show_calls = 0;
        live.turns_without_input = 0;
        let generation = live.generation;
        let hashes: Vec<String> = entries
            .iter()
            .map(|entry| format!("{:016x}", entry.hash))
            .collect();
        nmk_journal::record(
            path,
            NmkEvent::Digest,
            json!({"agent": agent, "events": entries.len(), "hashes": hashes}),
        );
        view.mailboxes.get_mut(agent).unwrap().in_flight = true;
        if role == NmkRole::M
            && let Some(last) = self.slots[index].data.nmk.log.back().map(|n| n.seq)
        {
            self.slots[index]
                .data
                .nmk
                .digest_seen
                .insert(agent.to_owned(), last);
            self.mark_workspace_store_dirty();
        }
        let tx = self.app_event_tx.clone();
        let path = path.to_owned();
        let agent = agent.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let result = receipt.result().await;
            (tx)(RuntimeEvent::Delivered(
                path, agent, generation, entries, result,
            ));
        });
    }

    /// Record a confirmed handoff, or put the batch back after a failure.
    /// Example: Codex queue accepted -> hashes remembered; 3 failures -> breaker.
    pub(super) fn nmk_delivered(
        &mut self,
        path: &Path,
        agent: &str,
        generation: u128,
        entries: Vec<MailEntry>,
        result: Result<(), String>,
    ) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        if view
            .live
            .get(agent)
            .is_none_or(|live| live.generation != generation)
        {
            // A restarted agent gets a recovery summary instead of this batch.
            return;
        }
        let mailbox = view.mailboxes.entry(agent.to_owned()).or_default();
        mailbox.in_flight = false;
        nmk_journal::record(
            path,
            if result.is_ok() {
                NmkEvent::Delivered
            } else {
                NmkEvent::DeliveryFailed
            },
            json!({"agent": agent, "events": entries.len(), "error": result.as_ref().err()}),
        );
        let codex = view
            .live
            .get(agent)
            .is_some_and(|live| live.kind == crate::agent::AgentKind::Codex);
        match result {
            Ok(()) => {
                mailbox.failures = 0;
                // Codex consumes the batch in its next turn; until that turn ends without a
                // provider error the batch is kept for one re-delivery (O-21).
                mailbox.unconfirmed = if codex { entries.clone() } else { Vec::new() };
                let more = mailbox.has_pending();
                let state = &mut self.slots[index].data.nmk;
                for entry in entries.iter().filter(|entry| entry.dedupe) {
                    state.remember_delivery(agent, entry.hash);
                }
                // A delivered handoff leaves the ledger and its 「交接」 mark goes away.
                if nmk_digest::drop_delivered_handoffs(state, agent) {
                    self.mark_nmk_topology_dirty(index);
                }
                self.mark_workspace_store_dirty();
                if more {
                    self.nmk_schedule_flush(path, agent);
                }
            }
            Err(error) => {
                mailbox.failures += 1;
                let failures = mailbox.failures;
                mailbox.requeue(entries);
                view.statuses.insert(agent.to_owned(), error.clone());
                self.pause_nmk_for_delivery_failure(path, agent, &error);
                if failures > MAX_REPEATS {
                    self.nmk_trip_breaker(
                        index,
                        agent,
                        &format!("delivery failed {failures} times: {error}"),
                    );
                }
                // Otherwise the next tick retries the same batch; it was never delivered.
            }
        }
    }

    /// Stop an agent that keeps replaying input, e.g. k1 ran one message 4 times -> stopped.
    pub(super) fn nmk_trip_breaker(&mut self, index: usize, agent: &str, reason: &str) {
        let state = &mut self.slots[index].data.nmk;
        if state.unhealthy.contains_key(agent) || !self.nmk_node_exists(index, agent) {
            return;
        }
        let state = &mut self.slots[index].data.nmk;
        state.unhealthy.insert(agent.to_owned(), reason.to_owned());
        let manager = state.workers.get(agent).map(|k| k.manager.clone());
        let path = self.slots[index].data.path.clone();
        nmk_journal::record(
            &path,
            NmkEvent::Breaker,
            json!({"agent": agent, "reason": reason}),
        );
        if let Some(view) = self.nmk_view_mut(&path)
            && let Some(mailbox) = view.mailboxes.get_mut(agent)
        {
            mailbox.clear();
        }
        self.stop_nmk_node(index, agent);
        // A replaying agent may have started test runners or servers; stop them too.
        self.nmk_reap(index, Some(agent));
        let status = format!("Repeat breaker: {reason}. Restart this agent to clear it.");
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .statuses
            .insert(agent.to_owned(), status.clone());
        self.push_toast(format!("{agent}: {status}"), ToastLevel::Error);
        self.mark_nmk_topology_dirty(index);
        if let Some(manager) = manager {
            self.nmk_notify(
                index,
                &manager,
                None,
                MailEntry::new(
                    None,
                    format!("breaker tripped on {agent}: {reason}. It stays stopped until the user restarts it; dispatch its open work to another K if needed."),
                ),
            );
        }
    }

    /// Apply a turn-state change from either provider, e.g. Codex title Working -> busy.
    /// Idle flushes the inbox; repeated turns without new input trip the breaker.
    pub(super) fn nmk_set_busy(&mut self, path: &Path, id: &str, busy: bool) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let Some(live) = view.live.get_mut(id) else {
            return;
        };
        let was = live.busy;
        live.busy = busy;
        if busy != was {
            nmk_journal::record(
                path,
                if busy { NmkEvent::Busy } else { NmkEvent::Idle },
                json!({"agent": id}),
            );
        }
        let mut trip = None;
        if busy && !was {
            live.turn_started_wall = Some(chrono::Utc::now());
            // A message the user queued during the previous turn starts this one, unless gsdv
            // handed a digest over after it (then the digest may be what runs).
            if let Some(queued) = live.queued_enter_at.take()
                && live.delivered_at.is_none_or(|delivered| delivered < queued)
            {
                live.user_enter_at = Some(Instant::now());
            }
            live.queued_enter_wall = None;
            live.turns_without_input += 1;
            // A new turn: protocol calls are counted afresh and an undelivered mark is moot.
            live.protocol_called = false;
            live.turn_connected = live.registered;
            live.undelivered = None;
            view.idle_since.remove(id);
            // One turn per handoff is normal; more than MAX_REPEATS extra turns with no new
            // input is the provider replaying the same queued message (the ENOSPC storm).
            if live.turns_without_input > 1 + MAX_REPEATS {
                trip = Some(live.turns_without_input);
            }
        } else if !busy && was {
            live.show_calls = 0;
            view.idle_since.insert(id.to_owned(), Instant::now());
        }
        // How a Codex turn ended is in its rollout: read it once, in the background (O-21).
        let turn_check = (!busy && was && live.kind == crate::agent::AgentKind::Codex)
            .then_some(live.turn_started_wall)
            .flatten()
            .map(|started| (live.generation, started));
        if busy != was {
            self.nmk_audit_turn(index, id, busy);
        }
        let session = turn_check.and_then(|_| {
            self.slots[index]
                .data
                .nmk
                .session(id, crate::agent::AgentKind::Codex)
                .map(str::to_owned)
        });
        if !busy && was && session.is_none() {
            // No rollout to read (Claude, or a Codex turn without a session): the turn is over.
            self.nmk_check_quiet_turn(index, id);
        }
        if let Some((generation, started)) = turn_check
            && let Some(session) = session
        {
            if let Some(mailbox) = self
                .nmk_view_mut(path)
                .and_then(|view| view.mailboxes.get_mut(id))
            {
                mailbox.checking = true;
            }
            let tx = self.app_event_tx.clone();
            let (path, id) = (path.to_owned(), id.to_owned());
            crate::task::spawn_on(&self.background_runtime, async move {
                let end = crate::codex_turns::turn_end(&session, started).await;
                (tx)(RuntimeEvent::TurnEnded(path, id, generation, end));
            });
        }
        if !busy && was {
            // 一轮结束（Codex 标题或 Claude Stop）：agent 可能改了共享目录里的可见文件。
            (self.present)(Presentation::CheckFiles(
                self.slots[index].data.path.clone(),
            ));
        }
        if !busy && was && crate::nmk_model::NmkRole::of(id) == Some(crate::nmk_model::NmkRole::N) {
            // An N turn ends after the user talked to it: one of the moments the shared
            // checkout is looked at (commits, edits) and a deferred check-off is tried.
            if let Some(view) = self.slots[index].nmk.as_mut() {
                view.tick_retry = true;
            }
            self.nmk_probe_repos(index);
        }
        if let Some(turns) = trip {
            self.nmk_trip_breaker(
                index,
                id,
                &format!("{turns} turns started without new input"),
            );
        } else if !busy && was {
            // The agent that ran `halt` stops once this turn (with the halt result) is over.
            self.nmk_finish_halt(index, Some(id));
            // A K whose change moved to a newer plan during this turn gets the latest shared
            // snapshot merged into its tree before the next digest (it waits for the tree).
            // (Switching to another change is the queue's job, right below.)
            let state = &self.slots[index].data.nmk;
            let active = state.active_assignment(id);
            if active.is_some()
                && state
                    .worktrees
                    .get(id)
                    .and_then(|tree| tree.change.as_deref())
                    == active
            {
                self.nmk_prepare_worktree(index, id);
            }
            // A K that delivered during this turn gets its next queued assignment now.
            self.nmk_advance_queue(index, id);
            self.nmk_schedule_flush(path, id);
        }
        self.nmk_publish_awake();
    }

    /// Apply how an agent's turn ended (read from its rollout). A provider failure (429,
    /// overload, account limit, dropped stream) keeps the work alive: the batch that turn got
    /// goes back to the front of the mailbox, M and K also get a note to continue, and one
    /// timer flushes again after the backoff; the node shows why. Any other end confirms the
    /// batch. Example: k4's digest turn ended with "429 Too Many Requests" -> re-delivered in 30 s.
    pub(super) fn nmk_turn_ended(
        &mut self,
        path: &Path,
        agent: &str,
        generation: u128,
        end: Option<crate::codex_turns::TurnEnd>,
    ) {
        use crate::codex_turns::{Failure, TurnEnd};
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        if view
            .live
            .get(agent)
            .is_none_or(|live| live.generation != generation)
        {
            return;
        }
        let mailbox = view.mailboxes.entry(agent.to_owned()).or_default();
        mailbox.checking = false;
        let Some(TurnEnd::Failed(reason)) = end else {
            // Completed, interrupted by the user, or no record: the batch was handled.
            mailbox.unconfirmed.clear();
            mailbox.retry_at = None;
            if std::mem::take(&mut mailbox.provider_failures) > 0 {
                view.statuses.remove(agent);
                self.mark_nmk_topology_dirty(index);
            }
            self.nmk_check_quiet_turn(index, agent);
            self.nmk_schedule_flush(path, agent);
            return;
        };
        let failure = Failure::of(&reason);
        mailbox.provider_failures += 1;
        let failures = mailbox.provider_failures;
        let delay = retry_delay(failures);
        mailbox.retry_at = Some(Instant::now() + delay);
        let batch = std::mem::take(&mut mailbox.unconfirmed);
        // The ledger delta of the lost digest is not in the batch: M's next digest starts
        // from the whole ledger again.
        view.digest_lines.remove(agent);
        let events = batch.len();
        let reason = reason.lines().next().unwrap_or_default().to_owned();
        // An N's own turns are the user's: they see the error in its terminal and type again.
        // M and K carry on by themselves, so they are told to continue even without a batch.
        let worker = NmkRole::of(agent) != Some(NmkRole::N);
        if worker || !batch.is_empty() {
            let note = MailEntry::recovery(format!(
                "{PROVIDER_NOTE}（{}：{reason}）。gsdv 重新投递这一轮的消息：先看台账与工作区现状再继续，已经成功的命令不要重复。",
                failure.label()
            ));
            let mut again = vec![note];
            // The note of an earlier failure is replaced, not repeated.
            again.extend(
                batch
                    .into_iter()
                    .filter(|entry| entry.dedupe || !entry.text.starts_with(PROVIDER_NOTE)),
            );
            mailbox.requeue(again);
        }
        let status = format!(
            "{}，{} 秒后重试（第 {failures} 次）：{reason}",
            failure.label(),
            delay.as_secs()
        );
        view.statuses.insert(agent.to_owned(), status.clone());
        nmk_journal::record(
            path,
            NmkEvent::ProviderRetry,
            json!({"agent": agent, "failures": failures, "delay_ms": delay.as_millis() as u64,
                "kind": failure.label(), "reason": reason, "events": events}),
        );
        if failures == 1 {
            self.push_toast(format!("{agent}: {status}"), ToastLevel::Warning);
        }
        self.mark_nmk_topology_dirty(index);
        // One timer per failure, not polling: the flush after it re-delivers.
        let tx = self.app_event_tx.clone();
        let (path, agent) = (path.to_owned(), agent.to_owned());
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(delay).await;
            (tx)(RuntimeEvent::Flush(path, agent));
        });
    }

    /// A K's turn ended without any protocol command while it holds an undelivered assignment
    /// that does not wait on the ledger (O-29, O-42: no hold, no gate in flight): mark it (its
    /// card shows 「空闲 · 未交付」) and add one line to its M's digest.
    /// gsdv does not nudge the K; M decides whether to `tell` it. No polling: this runs once per
    /// turn end. Example: k2 ended a turn on c7 without result / ask / depend -> m1 reads
    /// "k2 一轮结束但没交付 c7 …".
    pub(super) fn nmk_check_quiet_turn(&mut self, index: usize, id: &str) {
        if NmkRole::of(id) != Some(NmkRole::K) {
            return;
        }
        let path = self.slots[index].data.path.clone();
        // Whatever the user typed belonged to the turn that just ended.
        let user_typed = self
            .nmk_live_mut(&path, id)
            .is_some_and(|live| std::mem::take(&mut live.user_typed));
        let state = &self.slots[index].data.nmk;
        // A K held by `depend` / `block`, or whose delivery is in its gate, waits by design (O-42).
        let Some((change, manager, plan)) = state.active_assignment(id).and_then(|change| {
            let record = state
                .changes
                .get(change)
                .filter(|record| !record.worker_waits(id))?;
            Some((
                change.to_owned(),
                record.manager.clone(),
                record.plan_round(),
            ))
        }) else {
            return;
        };
        let Some(live) = self.nmk_live_mut(&path, id) else {
            return;
        };
        // Only a work turn that did nothing counts: not the startup `nmk connect` turn, not a
        // turn about something the user typed to this K.
        let quiet = !live.busy && !live.protocol_called && live.turn_connected && !user_typed;
        if !quiet {
            return;
        }
        live.undelivered = Some(change.clone());
        self.mark_render_dirty();
        nmk_journal::record(
            &path,
            NmkEvent::Undelivered,
            json!({"agent": id, "change": change}),
        );
        self.nmk_notify(
            index,
            &manager,
            None,
            // Not deduplicated: each quiet turn is a new fact (after a `tell` it may recur).
            MailEntry {
                dedupe: false,
                ..MailEntry::new(
                    Some((&change, plan)),
                    format!(
                        "{id} 一轮结束但没交付 {change}：这一轮没有 result / progress / ask / depend 等任何 gsdv 命令，{id} 现在空闲。gsdv 不会催它；要它接着做就 `tell {id} TEXT --change {change}`。"
                    ),
                )
            },
        );
    }

    /// Note human typing so its turns do not count as replays (nor as quiet work turns, O-29),
    /// e.g. Enter in K2's terminal.
    pub(super) fn nmk_user_input(&mut self, path: &Path, id: &str) {
        if let Some(live) = self.nmk_live_mut(path, id) {
            live.turns_without_input = 0;
            live.user_typed = true;
        }
    }
}
