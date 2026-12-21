//! gsdv's fallback nudge, only to an M: when its process runs and is idle, it has unread mail
//! and no nudge is in flight, gsdv sends the fixed 「看看 inbox」 ([`crate::nmk_nudge`]). At most
//! one is in flight per process; it clears only when the M runs `inbox` or the process
//! restarts. An M that never reads gets nothing more. A failed transport leaves nothing in
//! flight and is tried again at the M's next idle (no retry storm).
use super::*;
use crate::nmk_nudge::Address;

/// Where the nudge of one M process stands, e.g. InFlight after `codex queue` took it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace::nmk) enum Nudge {
    /// None in flight: the next check may send one.
    None,
    /// The transport has the n-th nudge of this process, e.g. Sending(2).
    Sending(u64),
    /// Delivered (or given as the first prompt): nothing more until the M runs `inbox`.
    InFlight,
    /// The transport failed: the M's next idle tries again.
    Failed,
}

impl WorkspaceRuntime {
    /// Send the nudge to M `id` of the workspace at `index` if it is due: the process runs and
    /// is idle, the M has unread mail, none is in flight, and its CLI's address is known (a
    /// later SessionStart checks again). Example: m1 idle with 3 unread -> one `codex queue`;
    /// m1 busy, or a nudge in flight -> nothing.
    pub(in crate::workspace::nmk) fn nmk_nudge(&mut self, index: usize, id: &str) {
        let path = self.slots[index].data.path.clone();
        let unread = self.slots[index]
            .data
            .nmk_ledger
            .get()
            .map_or(0, |ledger| ledger.unread_m(id));
        if unread == 0 {
            return;
        }
        let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        let alive = live.host.as_ref().is_some_and(|host| !host.has_exited());
        if live.role != AgentRole::M || live.nudge != Nudge::None || live.busy || !alive {
            return;
        }
        let address = match live.kind {
            AgentKind::Codex => live.session.clone().map(Address::Codex),
            AgentKind::Claude => live.inbox.clone().map(Address::Claude),
        };
        let Some(address) = address else {
            return;
        };
        live.nudges_sent += 1;
        let sent = live.nudges_sent;
        live.nudge = Nudge::Sending(sent);
        // The nudge is new input: the turn it starts is not a spin.
        live.turns.input();
        let (generation, env) = (live.generation, live.env.clone());
        let tx = self.app_event_tx.clone();
        let agent = id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let via = address.via();
            let result = crate::nmk_nudge::send(address, path.clone(), env).await;
            crate::nmk_journal::record(
                &path,
                NmkEvent::Nudge,
                serde_json::json!({"agent": agent, "via": via, "unread": unread,
                    "ok": result.is_ok(), "error": result.as_ref().err()}),
            );
            (tx)(RuntimeEvent::Nudged(path, agent, generation, sent, result));
        });
    }

    /// The transport's answer for nudge `sent` of process `generation`: delivered -> in flight;
    /// failed -> tried again at the next idle. A stale answer (process restarted, or the M ran
    /// `inbox` meanwhile) changes nothing. Example: (/w, "m1", g, 1, Err("exit 1")) -> Failed.
    pub(in crate::workspace::nmk) fn nmk_nudged(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
        sent: u64,
        result: Result<(), String>,
    ) {
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.generation == generation && live.nudge == Nudge::Sending(sent))
        else {
            return;
        };
        live.nudge = match result {
            Ok(()) => Nudge::InFlight,
            Err(error) => {
                log::warn!("NMK nudge to {id} failed: {error}");
                Nudge::Failed
            }
        };
    }

    /// M `id` ran `inbox`: nothing is in flight any more; mail that came after it gets the next
    /// nudge. Example: m1 reads, then one more mail at idle -> one more nudge.
    pub(in crate::workspace::nmk) fn nmk_inbox_read(&mut self, index: usize, id: &str) {
        if let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
        {
            live.nudge = Nudge::None;
        }
        self.nmk_nudge(index, id);
    }

    /// M `id` went idle (or its session became addressable): a failed nudge may go again, and a
    /// due one goes now. Example: m1's turn ends with 2 unread and no nudge in flight -> one
    /// nudge.
    pub(super) fn nmk_nudge_ready(&mut self, index: usize, id: &str) {
        if let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
            && live.nudge == Nudge::Failed
        {
            live.nudge = Nudge::None;
        }
        self.nmk_nudge(index, id);
    }
}
