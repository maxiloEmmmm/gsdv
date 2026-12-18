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
        let requirement = NmkRole::of(agent) == Some(NmkRole::N);
        // An N that is not running reads its pending decisions and reviews from its startup
        // backlog; other mail (e.g. a block item) waits in its mailbox. Either may make it a
        // candidate for a prepare start.
        if requirement && !live {
            self.nmk_prepare_soon(index);
            let state = &self.slots[index].data.nmk;
            if crate::nmk_digest::requirement_backlog(state, agent)
                .iter()
                .any(|shown| shown.hash == entry.hash)
            {
                return;
            }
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
        // without a tree keeps its mail until it has one again (its flush puts a K that gave
        // its tree up back in line, O-47).
        let checking = !view.git_ready && NmkRole::of(agent) != Some(NmkRole::N);
        let state = &self.slots[index].data.nmk;
        let unhealthy = state.unhealthy.contains_key(agent);
        let treeless =
            NmkRole::of(agent) == Some(NmkRole::K) && !state.worktrees.contains_key(agent);
        // An N is started by the prepare pump or by the user, never here.
        if !live
            && !requirement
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
        // Mail for a K that gave its tree up puts it back in line for one (O-47); it starts,
        // and gets this mail, once the tree is rebuilt.
        if NmkRole::of(agent) == Some(NmkRole::K)
            && self
                .nmk_view(path)
                .and_then(|view| view.mailboxes.get(agent))
                .is_some_and(|mailbox| mailbox.has_pending())
        {
            self.nmk_reclaim_worktree(index, agent);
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
        // A node the provider refused (O-63, `stalled` after connecting) gets nothing until
        // the user fixes its settings: the same request would be refused again.
        if !live.registered
            || live.stalled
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
        // gsdv started this N to work its inbox and the user has not opened it: the digest says
        // so (derived each time, so a re-delivered batch never carries a stale note).
        let prepared = role == NmkRole::N && !live.opened;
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
            // Nothing left to read: a prepared N no longer counts as preparing.
            if prepared {
                self.nmk_prepare_soon(index);
            }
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
        let text = nmk_digest::digest(agent, &entries, &ledger, &notes, granted);
        let text = if prepared {
            super::prepare::with_prepare_note(text)
        } else {
            text
        };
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
        live.turn_loop.input();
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
        let mailbox = view.mailboxes.get_mut(agent).unwrap();
        mailbox.in_flight = true;
        // The batch is in flight from this handoff on, not from its receipt: a turn that fails
        // at once may be judged before the receipt comes back (O-21).
        mailbox.unconfirmed = entries.clone();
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
    /// Example: Codex queue accepted -> hashes remembered, the batch waits for its turn's
    /// verdict; queue failed -> the batch back once; 3 failures -> breaker.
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
                // Codex consumes the batch in its next turn: the batch recorded at the handoff
                // stays for that turn's verdict (O-21). Claude has no verdict: this settles it.
                if !codex {
                    mailbox.unconfirmed.clear();
                }
                let more = mailbox.has_pending();
                let state = &mut self.slots[index].data.nmk;
                for entry in entries.iter().filter(|entry| entry.dedupe) {
                    state.remember_delivery(agent, entry.hash);
                }
                // Grant results, news and handoffs are settled by delivery.
                nmk_digest::drop_delivered_news(state, agent);
                self.mark_nmk_topology_dirty(index);
                self.mark_workspace_store_dirty();
                if more {
                    self.nmk_schedule_flush(path, agent);
                }
            }
            Err(error) => {
                mailbox.failures += 1;
                let failures = mailbox.failures;
                // Nothing reached the provider: the batch goes back unless a failed turn
                // already put it back.
                mailbox.requeue_in_flight(None, |_| false);
                view.statuses.insert(agent.to_owned(), error.clone());
                self.pause_nmk_for_delivery_failure(path, agent, &error);
                // A K's tree may be what failed (its folder deleted under it): the next
                // delivery waits for the tree check, which drops a gone tree.
                if NmkRole::of(agent) == Some(NmkRole::K) {
                    if let Some(view) = self.nmk_view_mut(path) {
                        view.trees_checked.remove(agent);
                    }
                    self.nmk_check_tree(index, agent);
                }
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

    /// Clear `agent`'s breaker trip when its cause was a missing folder (deliveries to a K
    /// running where its worktree no longer was), once the worktree module dropped that tree;
    /// true when cleared. Any other trip stays for the user.
    /// Example: k14 "delivery failed 3 times: … No such file or directory (os error 2)" -> true;
    /// k2 "3 turns in a row without new input …" -> false.
    pub(super) fn nmk_clear_missing_dir_trip(&mut self, index: usize, agent: &str) -> bool {
        let state = &mut self.slots[index].data.nmk;
        if !state
            .unhealthy
            .get(agent)
            .is_some_and(|reason| crate::nmk_worktree::missing_dir_trip(reason))
        {
            return false;
        }
        state.unhealthy.remove(agent);
        // A fresh trip later gets its one automatic restart again.
        state.breaker_restarted.remove(agent);
        self.mark_workspace_store_dirty();
        true
    }

    /// Stop an agent that loops, e.g. k1 replayed one message 4 times -> stopped. Its mail is
    /// kept. An M or K that work waits on (mail, open changes) is restarted at once, one time
    /// per trip ([`NmkState::breaker_restarted`]); a second trip before a turn of real progress,
    /// or an N, stays stopped and shows as a stall until the user restarts it.
    /// Example: m1 trips with 6 amends waiting -> restarted with a note; trips again -> stopped,
    /// 待确认 shows 「M1 已被熔断停止 · 挡住 …」.
    pub(super) fn nmk_trip_breaker(&mut self, index: usize, agent: &str, reason: &str) {
        let state = &mut self.slots[index].data.nmk;
        if state.unhealthy.contains_key(agent) || !self.nmk_node_exists(index, agent) {
            return;
        }
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let manager = state.workers.get(agent).map(|k| k.manager.clone());
        let role = NmkRole::of(agent);
        let mail = self
            .nmk_view(&path)
            .and_then(|view| view.mailboxes.get(agent))
            .is_some_and(|mailbox| mailbox.has_pending());
        let work = state.changes.values().any(|change| {
            change.open() && (change.manager == agent || change.worker_has_open_assignment(agent))
        });
        let restart = matches!(role, Some(NmkRole::M | NmkRole::K))
            && (mail || work)
            && !state.breaker_restarted.contains(agent);
        nmk_journal::record(
            &path,
            NmkEvent::Breaker,
            json!({"agent": agent, "reason": reason, "restart": restart}),
        );
        self.stop_nmk_node(index, agent);
        let status = if restart {
            self.slots[index]
                .data
                .nmk
                .breaker_restarted
                .insert(agent.to_owned());
            self.mark_workspace_store_dirty();
            // The waiting mail stays; the recovery summary of the new process goes first and
            // this note right after it.
            let launched = if self.nmk_reclaim_worktree(index, agent) {
                Ok(())
            } else {
                self.launch_nmk_node(index, agent, true)
            };
            if let Some(mailbox) = self
                .nmk_view_mut(&path)
                .map(|view| view.mailboxes.entry(agent.to_owned()).or_default())
            {
                let _ = mailbox.push(
                    MailEntry::recovery(format!(
                        "[NMK 熔断重启] gsdv 因「{reason}」停过你一次并已重启。先看台账与工作区现状，已经成功的命令不要重复；没有新的事可做就结束这一轮。再次熔断后不会自动重启，要等用户处理。"
                    )),
                    false,
                );
            }
            match launched {
                Ok(()) => format!("Repeat breaker: {reason}. gsdv restarted it once."),
                Err(error) => format!("Repeat breaker: {reason}. Restart failed: {error}"),
            }
        } else {
            self.slots[index]
                .data
                .nmk
                .unhealthy
                .insert(agent.to_owned(), reason.to_owned());
            format!("Repeat breaker: {reason}. Restart this agent to clear it.")
        };
        // A looping agent may have started test runners or servers; stop them too (after the
        // restart, so the new process is kept).
        self.nmk_reap(index, Some(agent));
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .statuses
            .insert(agent.to_owned(), status.clone());
        let level = if restart {
            ToastLevel::Warning
        } else {
            ToastLevel::Error
        };
        self.push_toast(format!("{agent}: {status}"), level);
        self.mark_nmk_topology_dirty(index);
        if let Some(manager) = manager {
            let text = if restart {
                format!(
                    "breaker tripped on {agent}: {reason}. gsdv restarted it once; it goes on with its open work."
                )
            } else {
                format!(
                    "breaker tripped on {agent}: {reason}. It stays stopped until the user restarts it; dispatch its open work to another K if needed."
                )
            };
            self.nmk_notify(index, &manager, None, MailEntry::new(None, text));
        }
        // Surface it now, not at the next tick.
        self.nmk_check_stalls(index);
    }

    /// Apply a turn-state change from either provider, e.g. Codex title Working -> busy.
    /// Idle flushes the inbox; a turn loop ([`crate::nmk_turn_loop`]) trips the breaker.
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
        let mut verdict = None;
        if busy && !was {
            live.turn_loop.turn_start();
            // A new turn: protocol calls are counted afresh and an undelivered mark is moot.
            live.protocol_called = false;
            live.turn_connected = live.registered;
            live.undelivered = None;
            view.idle_since.remove(id);
        } else if !busy && was {
            // Turns that bring nothing in and do nothing new are a loop (a provider replaying a
            // queued message, the ENOSPC storm); turns that send new commands are work.
            verdict = Some(live.turn_loop.turn_end());
            live.show_calls = 0;
            // The session registers inside the startup `nmk connect` turn, so the first turn
            // to end after that is the startup turn.
            live.startup_turn_ended |= live.registered;
            // Digests are handed over only while idle, so a turn ending after one began after it.
            live.digest_turn_ended |= live.delivered_at.is_some();
            view.idle_since.insert(id.to_owned(), Instant::now());
        }
        // How a Codex turn ended is in its rollout: read it once, in the background (O-21),
        // from the records after the last judged turn.
        let turn_check = (!busy && was && live.kind == crate::agent::AgentKind::Codex)
            .then_some((live.generation, live.rollout_from));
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
        if let Some((generation, from)) = turn_check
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
                let end = crate::codex_turns::turn_end(&session, from).await;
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
        // A turn of real progress gives back the one restart after a breaker trip.
        if verdict == Some(crate::nmk_turn_loop::TurnVerdict::Progress)
            && self.slots[index].data.nmk.breaker_restarted.remove(id)
        {
            self.mark_workspace_store_dirty();
        }
        if let Some(crate::nmk_turn_loop::TurnVerdict::Loop(turns)) = verdict {
            self.nmk_trip_breaker(
                index,
                id,
                &format!("{turns} turns in a row without new input or a new command"),
            );
        } else if !busy && was {
            // The agent that ran `halt` stops once this turn (with the halt result) is over.
            self.nmk_finish_halt(index, Some(id));
            // An N's turn ended: perhaps its first digest turn, which frees a prepare slot.
            if NmkRole::of(id) == Some(NmkRole::N) {
                self.nmk_prepare_soon(index);
            }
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
        // A K waiting for a test machine gives its worktree up as its turn ends.
        self.nmk_yield_for_env(index, id);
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
}
