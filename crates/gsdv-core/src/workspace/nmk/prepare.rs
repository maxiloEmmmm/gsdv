//! Prepare starts of N, derived from facts the runtime already owns; nothing here is stored.
//!
//! - Attended: the user came to the N's running process (opened it, its menu, typed into it);
//!   `LiveNode::attended`, written only by [`WorkspaceRuntime::nmk_attend`], ends with the
//!   process. While an N is not attended, every turn of it is restricted (commands that take
//!   effect at once on the user's behalf are refused) and every digest opens with the prepare
//!   note.
//! - Candidate: an N with no process, not stopped by the user, not held by the breaker, with an
//!   item awaiting the user that it has not read yet (drafts do not count).
//! - Preparing: an unattended N whose process runs, has not stalled before connecting, and whose
//!   first digest turn has not ended yet while it has something to read.
//!
//! The pump starts candidates in workflow order until [`MAX_PREPARING`] Ns are preparing. It
//! is scheduled (never run inside the caller) on every event that can change these facts, so a
//! gsdv restart, a pause or a stop needs no queue of its own.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkDecisionKind, NmkRole, NmkTaskKind};
use crate::nmk_socket::Command;
use serde_json::json;

/// Ns preparing at once, e.g. a fourth N with a new question waits until one of three is done.
const MAX_PREPARING: usize = 3;

/// What gsdv answers a command that would take effect on the user's behalf before the user came.
const UNATTENDED_REFUSAL: &str = "用户还没来到这个 N（这一轮不是用户开启的，gsdv 先启动你做准备）：不能替用户做立即生效的改动（spec 编辑 / add-* / init、request、depend --decision、notify、handoff、withdraw、start-steps、submit、answer 自己的待确认问题、discard 草稿）。只读文档、分析待处理项、起草答复（`answer` 决策、`accept` / `return` / `amend` 进入待发出），打算改的写进给用户的消息，等用户来了再做。";

/// The head of every digest to an N the user has not come to yet.
const PREPARE_NOTE: &str = "[NMK prepare] 用户还没打开你：gsdv 先启动你，为待处理项做准备。读相关文档，逐项分析，起草答复（`answer` 决策、`accept` / `return` / `amend` 进入待发出），最后用一条简短消息说明在等什么、你的建议。用户来之前不做立即生效的改动（spec 编辑、request、depend --decision、notify、handoff、withdraw、start-steps、submit、answer 自己的待确认问题、discard 都会被拒）。";

/// Whether `command` of an N takes effect at once on the user's behalf (an unattended N may
/// not run it); a command that only drafts for the user's `done` does not.
/// Example: `spec edit` -> true; `accept` (a draft) or `show` -> false; `answer d3` -> true
/// only when d3 is the N's own local question (answered at once).
fn immediate(state: &crate::nmk_model::NmkState, command: &Command) -> bool {
    match command {
        Command::Answer { id, .. } => state
            .decisions
            .get(id)
            .is_some_and(|decision| decision.kind == NmkDecisionKind::LocalQuestion),
        command => matches!(
            command,
            Command::SpecEdit { .. }
                | Command::SpecAddStep { .. }
                | Command::SpecInit { .. }
                | Command::SpecAddProject { .. }
                | Command::SpecAddTask { .. }
                | Command::Request { .. }
                | Command::DependDecision { .. }
                | Command::Notify { .. }
                | Command::Handoff { .. }
                | Command::HandoffWithdraw { .. }
                | Command::Withdraw { .. }
                | Command::StartSteps { .. }
                | Command::Submit { .. }
                | Command::Discard { .. }
        ),
    }
}

/// A digest with the prepare note in front, e.g. "[NMK digest …]" -> "[NMK prepare] …\n\n[NMK digest …]".
pub(super) fn with_prepare_note(digest: String) -> String {
    format!("{PREPARE_NOTE}\n\n{digest}")
}

impl WorkspaceRuntime {
    /// Recompute prepare starts after the current event: the pump runs from the drain, so a
    /// caller that stops and starts a node in one step (Restart) is done first.
    /// Example: n-a stopped -> `PrepareNs(/w)` queued -> the pump may start n-d.
    pub(super) fn nmk_prepare_soon(&self, index: usize) {
        if let Some(slot) = self.slots.get(index) {
            (self.app_event_tx)(RuntimeEvent::PrepareNs(slot.data.path.clone()));
        }
    }

    /// The user came to `id`'s running process (opened it, used its menu, typed into it): its
    /// turns are the user's from now on and it no longer takes a prepare slot. Only Ns are
    /// tracked. Example: n-e prepared by gsdv, user clicks it -> `prepare opened`, pump.
    pub(super) fn nmk_attend(&mut self, index: usize, id: &str) {
        if NmkRole::of(id) != Some(NmkRole::N) {
            return;
        }
        let path = self.slots[index].data.path.clone();
        let Some(live) = self.nmk_live_mut(&path, id) else {
            return;
        };
        if std::mem::replace(&mut live.attended, true) {
            return;
        }
        let read = live.delivered_at.is_some();
        // The user's start went through: an earlier failed start no longer holds it back.
        if let Some(view) = self.nmk_view_mut(&path) {
            view.start_failed.remove(id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "opened", "read": read}),
        );
        self.nmk_prepare_soon(index);
    }

    /// Whether `id` counts against the prepare cap: an unattended N whose process runs, has
    /// not stalled, has not ended its first digest turn, and has something to read or is at it.
    /// Example: n-a started by the pump, digest delivered, turn running -> true; after that
    /// turn ended, once the user opened it, or m1 -> false.
    fn nmk_preparing(&self, index: usize, id: &str) -> bool {
        if NmkRole::of(id) != Some(NmkRole::N) {
            return false;
        }
        let Some(view) = self.slots.get(index).and_then(|slot| slot.nmk.as_ref()) else {
            return false;
        };
        let Some(live) = view.live.get(id) else {
            return false;
        };
        let reading = view
            .mailboxes
            .get(id)
            .is_some_and(|mailbox| mailbox.has_pending() || mailbox.in_flight);
        self.nmk_host_running(index, id)
            && !live.attended
            && !live.stalled
            && !live.digest_turn_ended
            && (live.busy || live.delivered_at.is_some() || reading)
    }

    /// An N's start failed before a process ran (refused launch, PTY not opened): it keeps
    /// its failed status and is not started to prepare again until the user opens it
    /// (journal `prepare failed` with the `error`).
    /// Example: n-c's PTY failed to open ("No such file") -> no retry on later pumps, no
    /// repeated notice.
    pub(super) fn nmk_start_failed(&mut self, index: usize, id: &str, error: &str) {
        if NmkRole::of(id) != Some(NmkRole::N) {
            return;
        }
        let Some(slot) = self.slots.get_mut(index) else {
            return;
        };
        slot.nmk
            .get_or_insert_default()
            .start_failed
            .insert(id.to_owned());
        nmk_journal::record(
            &slot.data.path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "failed", "error": error}),
        );
    }

    /// Whether gsdv may start `id` to prepare: an N with no process and no failed start (a
    /// process that exited, or a start that failed, keeps its status until the user opens it
    /// again), not stopped by the user, not held by the breaker, with an item awaiting the
    /// user (`awaiting`) and something it has not read.
    /// Example: n-b with escalation d3 never delivered to it -> true; the same N after it read
    /// d3 in an earlier session -> false.
    fn nmk_prepare_candidate(&self, index: usize, id: &str, awaiting: &BTreeSet<&str>) -> bool {
        let state = &self.slots[index].data.nmk;
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return false;
        };
        if view.live.contains_key(id)
            || view.start_failed.contains(id)
            || !awaiting.contains(id)
            || state.agent_config(id).stopped
            || state.unhealthy.contains_key(id)
        {
            return false;
        }
        view.mailboxes
            .get(id)
            .is_some_and(crate::nmk_mailbox::Mailbox::has_pending)
            || crate::nmk_digest::requirement_backlog(state, id)
                .iter()
                .any(|entry| !state.was_delivered(id, entry.hash))
    }

    /// Start candidates in workflow order until [`MAX_PREPARING`] Ns are preparing; nothing
    /// while NMK is paused or before the engine and the first workflow load are in. A start
    /// that fails is shown on the node once and not tried again until the user opens it.
    /// Example: 5 candidates, none preparing -> the first 3 start (`prepare started`); one
    /// of them ends its first digest turn -> the 4th starts.
    pub(super) fn nmk_prepare_pump(&mut self, index: usize) {
        let Some(slot) = self.slots.get(index) else {
            return;
        };
        let Some(view) = slot.nmk.as_ref() else {
            return;
        };
        if *self.workspace_store_paused.borrow()
            || slot.data.nmk.environment_pause.is_some()
            || view.engine() != crate::workspace::nmk_entry::EngineStage::Ready
            || !view.facts.loaded
        {
            return;
        }
        let preparing = view
            .live
            .keys()
            .filter(|id| self.nmk_preparing(index, id))
            .count();
        if preparing >= MAX_PREPARING {
            return;
        }
        let awaiting = crate::nmk_replies::awaiting_analysis(&slot.data.nmk);
        let starts: Vec<String> = view
            .requirements
            .iter()
            .filter(|node| self.nmk_prepare_candidate(index, &node.id, &awaiting))
            .take(MAX_PREPARING - preparing)
            .map(|node| node.id.clone())
            .collect();
        let path = slot.data.path.clone();
        for id in starts {
            if let Err(error) = self.launch_nmk_node(index, &id, true) {
                self.slots[index]
                    .nmk
                    .get_or_insert_default()
                    .statuses
                    .insert(id.clone(), error.clone());
                self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
                self.nmk_start_failed(index, &id, &error);
                continue;
            }
            nmk_journal::record(
                &path,
                NmkEvent::Prepare,
                json!({"agent": id, "state": "started"}),
            );
        }
    }

    /// Refuse a command of an N the user has not come to when it takes effect at once on the
    /// user's behalf. A step's submit permission (O-46) is the user's and still works.
    /// Example: unattended n-a `spec edit` -> Some(refusal); `answer d3` (a draft) -> None.
    pub(super) fn nmk_prepare_refusal(
        &self,
        index: usize,
        actor: &str,
        command: &Command,
    ) -> Option<String> {
        if NmkRole::of(actor) != Some(NmkRole::N) {
            return None;
        }
        let attended = self
            .nmk_view(&self.slots[index].data.path)
            .and_then(|view| view.live.get(actor))
            .is_none_or(|live| live.attended);
        let state = &self.slots[index].data.nmk;
        if attended || !immediate(state, command) {
            return None;
        }
        let granted = matches!(
            command,
            Command::Submit {
                kind: NmkTaskKind::Development,
                ..
            }
        ) && state.submit_grant(actor).is_some();
        (!granted).then(|| UNATTENDED_REFUSAL.to_owned())
    }
}
