//! gsdv's nudges, only to an M and only from gsdv's own facts: whether the M is in a turn does
//! not matter, both CLIs queue a message themselves. One check on each tick decides:
//! - new mail: mail unread for [`mail_after`], or one a stopped K waits for at once
//!   ([`crate::nmk_ledger::Ledger::tell_m`]) -> 「看看 inbox」 ([`crate::nmk_nudge::TEXT`]), one
//!   until the M runs `inbox`;
//! - quiet: no `gsdv nmk` command from the M's process (its K's count) for [`quiet_after`] while
//!   it has unfinished business -> [`crate::nmk_nudge::TODO_TEXT`], or 「看看 inbox」 when only
//!   mail is left; also when an earlier nudge was lost (an Esc in the M). A change with a question
//!   the user has not answered is none of it: the answer wakes its K.
//!
//! A failed transport changes nothing: the next check sends by the same rules, [`mail_after`]
//! after the failure at the earliest.
use super::*;
use crate::nmk_nudge::Address;
use std::time::{Duration, Instant};

/// Seconds from environment variable `name`, else `default`, e.g. ("GSDV_NMK_MAIL_NUDGE_SECS",
/// 30) unset -> 30 s.
fn seconds(name: &str, default: u64) -> Duration {
    let set = std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok());
    Duration::from_secs(set.unwrap_or(default))
}

/// How long mail stays unread before its M is nudged: 30 s, or `GSDV_NMK_MAIL_NUDGE_SECS`.
fn mail_after() -> Duration {
    seconds("GSDV_NMK_MAIL_NUDGE_SECS", 30)
}

/// How long an M with unfinished business runs no command before it is nudged: 30 minutes, or
/// `GSDV_NMK_QUIET_NUDGE_SECS`.
fn quiet_after() -> Duration {
    seconds("GSDV_NMK_QUIET_NUDGE_SECS", 30 * 60)
}

/// Where the nudges of one M process stand, e.g. just launched: told, quiet since now.
#[derive(Debug, Clone, Copy)]
pub(in crate::workspace::nmk) struct Nudges {
    /// 「看看 inbox」 reached the M and it has not run `inbox` since: new mail sends nothing.
    told: bool,
    /// The transport has a nudge: whether it is 「看看 inbox」.
    sending: Option<bool>,
    /// When the last nudge failed to reach the M; None when it got there or before the first.
    failed: Option<Instant>,
    /// The last `gsdv nmk` command from the process, or a delivered nudge, or the launch.
    quiet_since: Instant,
}

impl Nudges {
    /// A process just launched; `told` when its first prompt is the nudge (an M's).
    pub(super) fn new(told: bool) -> Self {
        Self {
            told,
            sending: None,
            failed: None,
            quiet_since: Instant::now(),
        }
    }
}

/// A nudge that is due, e.g. {todo: false, quiet: true, unread: 3}.
struct Due {
    /// Send the todo text instead of 「看看 inbox」.
    todo: bool,
    /// Due by the quiet rule, not by new mail (for the journal).
    quiet: bool,
    /// Unread mail of the M, e.g. 3 (for the journal).
    unread: usize,
}

impl WorkspaceRuntime {
    /// Nudge every M that is due, on each tick; nothing while the workspace is paused.
    /// Example: m1's mail 30 s old and unread, or c34's `--cmd` just failed -> 「看看 inbox」 once; m2 without a command for 30
    /// minutes and c35 unclaimed -> the todo text; m3's K ran `inbox` a minute ago -> nothing.
    pub(in crate::workspace::nmk) fn nmk_nudge_due(&mut self) {
        for index in 0..self.slots.len() {
            let Some(view) = self.slots[index].nmk.as_ref() else {
                continue;
            };
            let due: Vec<(String, Due)> = view
                .live
                .iter()
                .filter(|(_, live)| live.role == AgentRole::M)
                .filter_map(|(id, live)| Some((id.clone(), self.nmk_due(index, id, live)?)))
                .collect();
            for (id, due) in due {
                self.nmk_send_nudge(index, &id, due);
            }
        }
    }

    /// The nudge M `id` is due now, if any (the module's rules). Example: told already, quiet
    /// for 5 minutes -> None.
    fn nmk_due(&self, index: usize, id: &str, live: &LiveNode) -> Option<Due> {
        let nudges = &live.nudges;
        let resting = nudges
            .failed
            .is_some_and(|failed| failed.elapsed() < mail_after());
        if nudges.sending.is_some() || resting {
            return None;
        }
        let slot = &self.slots[index];
        let ledger = slot.data.nmk_ledger.get().ok()?;
        if ledger.environment_pause.is_some() {
            return None;
        }
        let unread = ledger.unread_m(id);
        let waited = crate::file_sink::now_ms().saturating_sub(mail_after().as_millis() as u64);
        if !nudges.told && ledger.tell_m(id, waited) {
            return Some(Due {
                todo: false,
                quiet: false,
                unread,
            });
        }
        if nudges.quiet_since.elapsed() < quiet_after() {
            return None;
        }
        let view = slot.nmk.as_ref()?;
        let todo = ledger.changes.iter().any(|(change_id, change)| {
            change.m == *id
                && crate::nmk_read::needs_m(ledger, change_id, change)
                // Asked and not answered yet: it waits for the user, registered or not.
                && crate::nmk_read::asked(ledger, change_id, change).is_none()
        }) || !crate::nmk_read::todo(
            ledger,
            &view.requirements,
            &view.facts.graph,
            crate::nmk_read::TodoScope::M(id),
        )
        .not_started
        .is_empty();
        (todo || unread > 0).then_some(Due {
            todo,
            quiet: true,
            unread,
        })
    }

    /// Hand a due nudge to M `id`'s CLI if its process runs and its address is known (else a
    /// later tick tries). Example: m1 with 3 unread -> `codex queue` with 「看看 inbox」.
    fn nmk_send_nudge(&mut self, index: usize, id: &str, due: Due) {
        let path = self.slots[index].data.path.clone();
        let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        if !live.host.as_ref().is_some_and(|host| !host.has_exited()) {
            return;
        }
        let address = match live.kind {
            AgentKind::Codex => live.session.clone().map(Address::Codex),
            AgentKind::Claude => live.inbox.clone().map(Address::Claude),
        };
        let Some(address) = address else {
            return;
        };
        live.nudges.sending = Some(!due.todo);
        // The nudge is new input: the turn it starts is not a spin.
        live.turns.input();
        let (generation, env) = (live.generation, live.env.clone());
        let tx = self.app_event_tx.clone();
        let agent = id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let (text, name) = match due.todo {
                true => (crate::nmk_nudge::TODO_TEXT, "todo"),
                false => (crate::nmk_nudge::TEXT, "inbox"),
            };
            let via = address.via();
            let result = crate::nmk_nudge::send(address, path.clone(), env, text).await;
            crate::nmk_journal::record(
                &path,
                NmkEvent::Nudge,
                serde_json::json!({"agent": agent, "via": via, "text": name,
                    "quiet": due.quiet, "unread": due.unread,
                    "ok": result.is_ok(), "error": result.as_ref().err()}),
            );
            (tx)(RuntimeEvent::Nudged(path, agent, generation, result));
        });
    }

    /// The transport's answer for the nudge of process `generation`: delivered -> the M is told
    /// and its quiet time starts over; failed -> as if nothing was sent. An `inbox` meanwhile
    /// cleared it already; a restarted process ignores it.
    /// Example: (/w, "m1", g, Err("exit 1")) -> the next check tries again.
    pub(in crate::workspace::nmk) fn nmk_nudged(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
        result: Result<(), String>,
    ) {
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.generation == generation)
        else {
            return;
        };
        let sending = live.nudges.sending.take();
        match result {
            Ok(()) => {
                live.nudges.failed = None;
                live.nudges.told |= sending == Some(true);
                live.nudges.quiet_since = Instant::now();
            }
            Err(error) => {
                live.nudges.failed = Some(Instant::now());
                log::warn!("NMK nudge to {id} failed: {error}");
            }
        }
    }

    /// A `gsdv nmk` command came from M `id`'s process, its own or a K's: it is not quiet; its
    /// own `inbox` (`read`) also ends what the last nudge told. Example: `--as k13 worktree` ->
    /// 30 more minutes before the quiet nudge.
    pub(in crate::workspace::nmk) fn nmk_nudge_command(
        &mut self,
        index: usize,
        id: &str,
        read: bool,
    ) {
        let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        live.nudges.quiet_since = Instant::now();
        if read {
            live.nudges.told = false;
            if live.nudges.sending == Some(true) {
                live.nudges.sending = Some(false);
            }
        }
    }
}
