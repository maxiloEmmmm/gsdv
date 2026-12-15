//! Prepare starts of N: an N that is not running gets a pending item (a decision, a delivery to
//! review, a block item) -> gsdv starts it so it has read and analysed its items when the user
//! arrives. At most [`MAX_PREPARING`] Ns are in their prepare turn at once; the others wait in
//! arrival order. A prepare turn ends when the N goes idle after its first digest; the N keeps
//! running. The user opening an N bypasses the cap and ends its prepare mode. This module is the
//! only owner of the prepare queue.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkRole, NmkTaskKind};
use crate::nmk_socket::Command;
use serde_json::json;

/// Ns in a prepare turn at once, e.g. a fourth N with a new question waits for a slot.
const MAX_PREPARING: usize = 3;

/// What gsdv answers a command that would change something for the user in a prepare turn.
const PREPARE_REFUSAL: &str = "这一轮由 gsdv 开启，用于在用户到来前做准备；用户不在这里，不能替用户改动任何东西（spec 编辑、request、submit、start-steps、accept / return / amend、notify、handoff）。只读文档、分析待处理项、起草答复（`answer` 进入待发出），然后结束本轮等用户来。";

/// The first lines of a prepare digest: who opened this turn and what it is for.
const PREPARE_NOTE: &str = "[NMK prepare] 这一轮由 gsdv 开启：你有待处理项，用户还没打开你。读相关文档，逐项分析，起草答复（`answer` 进入待发出），最后用一条简短消息说明在等什么、你的建议。用户到来之前不改动任何东西（spec 编辑、request、submit、accept / return / amend、notify、handoff 都会被拒）。";

/// Hash of [`PREPARE_NOTE`] in a batch, so a requeued batch does not get a second copy.
const PREPARE_NOTE_HASH: u64 = 0x7072_6570_6172_6531;

/// The prepare queue of one workspace, e.g. three Ns preparing and two waiting.
#[derive(Debug, Default)]
pub struct PrepareQueue {
    /// Ns in their prepare turn and the process generation gsdv started for each, e.g.
    /// {"n-…-ab12": 0x3f…}; a restarted or stopped process no longer holds its slot.
    running: BTreeMap<String, u128>,
    /// Ns waiting for a slot, oldest first, e.g. ["n-…-cd34"].
    waiting: VecDeque<String>,
}

/// Whether `command` changes something on the user's behalf, which a prepare turn may not do.
/// Example: `spec edit` -> true; `answer` (a draft) or `show` -> false.
fn changes_for_user(command: &Command) -> bool {
    matches!(
        command,
        Command::SpecEdit { .. }
            | Command::SpecAddStep { .. }
            | Command::SpecInit { .. }
            | Command::SpecAddProject { .. }
            | Command::SpecAddTask { .. }
            | Command::Request { .. }
            | Command::Submit { .. }
            | Command::StartSteps { .. }
            | Command::Accept { .. }
            | Command::Return { .. }
            | Command::Amend { .. }
            | Command::Notify { .. }
            | Command::Handoff { .. }
            | Command::HandoffWithdraw { .. }
    )
}

impl WorkspaceRuntime {
    /// Start a non-running N that got a pending item, or queue it for a slot. True when the N
    /// is (now) started or waiting, so its mail is kept; false leaves it to the user as before.
    /// Example: n-a with a new question and 2 Ns preparing -> started, true; with 3 -> queued.
    pub(super) fn nmk_prepare(&mut self, index: usize, id: &str) -> bool {
        let waiting = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.prepare.waiting.iter().any(|queued| queued == id));
        if waiting {
            return true;
        }
        if !crate::nmk_replies::has_pending(&self.slots[index].data.nmk, id)
            || !self.nmk_prepare_allowed(index, id)
        {
            return false;
        }
        // Earlier waiters first, and slots of stopped processes back to the pool.
        self.nmk_prepare_pump(index);
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.prepare.running.len() < MAX_PREPARING {
            return self.nmk_prepare_start(index, id);
        }
        view.prepare.waiting.push_back(id.to_owned());
        let waiting = view.prepare.waiting.len();
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "queued", "waiting": waiting}),
        );
        true
    }

    /// Whether gsdv may start `id` to prepare: a known N the user has not stopped, not held by
    /// the breaker, while NMK is not paused. Example: an N stopped from its menu -> false.
    fn nmk_prepare_allowed(&self, index: usize, id: &str) -> bool {
        let state = &self.slots[index].data.nmk;
        !*self.workspace_store_paused.borrow()
            && state.environment_pause.is_none()
            && !state.agent_config(id).stopped
            && !state.unhealthy.contains_key(id)
            && self.nmk_requirements(index).iter().any(|n| n.id == id)
    }

    /// Launch `id` in prepare mode and take a slot for it. Example: n-a -> `start`, then
    /// `prepare {state: started}`; a failed launch shows its error on the node.
    fn nmk_prepare_start(&mut self, index: usize, id: &str) -> bool {
        let path = self.slots[index].data.path.clone();
        if let Err(error) = self.launch_nmk_node(index, id, true) {
            self.slots[index]
                .nmk
                .get_or_insert_default()
                .statuses
                .insert(id.to_owned(), error.clone());
            self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
            return false;
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        let Some(generation) = view.live.get(id).map(|live| live.generation) else {
            return false;
        };
        view.prepare.running.insert(id.to_owned(), generation);
        nmk_journal::record(
            &path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "started"}),
        );
        true
    }

    /// Free the slots of Ns whose prepare process is gone, then start waiting Ns while slots
    /// are free. A waiting N whose items were settled meanwhile is skipped and its held mail
    /// dropped (it would have been dropped without the queue too).
    /// Example: n-a stopped while preparing, n-d waiting -> n-d starts.
    pub(super) fn nmk_prepare_pump(&mut self, index: usize) {
        if index >= self.slots.len() {
            return;
        }
        let path = self.slots[index].data.path.clone();
        let running: Vec<String> = self.slots[index]
            .nmk
            .as_ref()
            .map(|view| view.prepare.running.keys().cloned().collect())
            .unwrap_or_default();
        let gone: Vec<String> = running
            .into_iter()
            .filter(|id| !self.nmk_preparing(index, id) || !self.nmk_host_running(index, id))
            .collect();
        for id in gone {
            if let Some(view) = self.slots[index].nmk.as_mut() {
                view.prepare.running.remove(&id);
            }
            nmk_journal::record(
                &path,
                NmkEvent::Prepare,
                json!({"agent": id, "state": "done", "why": "stopped"}),
            );
        }
        loop {
            let Some(view) = self.slots[index].nmk.as_mut() else {
                return;
            };
            if view.prepare.running.len() >= MAX_PREPARING {
                return;
            }
            let Some(id) = view.prepare.waiting.front().cloned() else {
                return;
            };
            // A pause holds the queue as it is; the resume pumps it again.
            if *self.workspace_store_paused.borrow()
                || self.slots[index].data.nmk.environment_pause.is_some()
            {
                return;
            }
            let view = self.slots[index].nmk.get_or_insert_default();
            view.prepare.waiting.pop_front();
            if !crate::nmk_replies::has_pending(&self.slots[index].data.nmk, &id)
                || !self.nmk_prepare_allowed(index, &id)
            {
                if let Some(mailbox) = self.slots[index]
                    .nmk
                    .as_mut()
                    .and_then(|view| view.mailboxes.get_mut(&id))
                {
                    mailbox.clear();
                }
                nmk_journal::record(
                    &path,
                    NmkEvent::Prepare,
                    json!({"agent": id, "state": "skipped"}),
                );
                continue;
            }
            self.nmk_prepare_start(index, &id);
        }
    }

    /// Whether `id` is in its prepare turn: gsdv started this process to prepare and the user
    /// has not opened it since. Example: n-a started for a question, no digest turn ended -> true.
    pub(super) fn nmk_preparing(&self, index: usize, id: &str) -> bool {
        let Some(view) = self.slots.get(index).and_then(|slot| slot.nmk.as_ref()) else {
            return false;
        };
        view.prepare.running.get(id).is_some_and(|generation| {
            view.live
                .get(id)
                .is_some_and(|live| live.generation == *generation)
        })
    }

    /// End `id`'s prepare mode (`why`: "idle" after its prepare turn, "nothing" when there was
    /// nothing to deliver) and give its slot to the next waiting N. Example: n-a idle -> n-d starts.
    pub(super) fn nmk_prepare_finish(&mut self, index: usize, id: &str, why: &str) {
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if view.prepare.running.remove(id).is_none() {
            return;
        }
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "done", "why": why}),
        );
        self.nmk_prepare_pump(index);
    }

    /// An N turn ended: the prepare turn is over once a digest went out to this process.
    /// Example: n-a idle after its prepare digest -> slot freed; idle after `nmk connect` -> kept.
    pub(super) fn nmk_prepare_turn_ended(&mut self, index: usize, id: &str) {
        let delivered = self.slots[index]
            .nmk
            .as_ref()
            .and_then(|view| view.live.get(id))
            .is_some_and(|live| live.delivered_at.is_some());
        if delivered && self.nmk_preparing(index, id) {
            self.nmk_prepare_finish(index, id, "idle");
        }
    }

    /// The user opens `id`: it leaves the queue (it starts now, past the cap) or its prepare
    /// mode ends (the user is here). Example: n-e waiting behind 3 Ns, user clicks it -> started.
    pub(super) fn nmk_prepare_user_opened(&mut self, index: usize, id: &str) {
        let Some(view) = self.slots.get_mut(index).and_then(|slot| slot.nmk.as_mut()) else {
            return;
        };
        let before = view.prepare.waiting.len();
        view.prepare.waiting.retain(|queued| queued != id);
        let dequeued = view.prepare.waiting.len() != before;
        let running = view.prepare.running.remove(id).is_some();
        if !dequeued && !running {
            return;
        }
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "opened", "waiting": dequeued}),
        );
        if running {
            self.nmk_prepare_pump(index);
        }
    }

    /// Put the prepare note at the head of a digest batch for an N in its prepare turn.
    /// Example: [d3 question] -> [prepare note, d3 question]; a requeued batch keeps one note.
    pub(super) fn nmk_prepare_note(entries: &mut Vec<MailEntry>) {
        if entries.iter().any(|entry| entry.hash == PREPARE_NOTE_HASH) {
            return;
        }
        entries.insert(
            0,
            MailEntry {
                hash: PREPARE_NOTE_HASH,
                ..MailEntry::recovery(PREPARE_NOTE.to_owned())
            },
        );
    }

    /// Refuse a command that changes something for the user in a prepare turn: the N is
    /// preparing and the user did not open this turn. A step's submit permission (O-46) is the
    /// user's and still works. Example: prepare turn, `spec edit` -> Some(refusal); `answer` -> None.
    pub(super) fn nmk_prepare_refusal(
        &self,
        index: usize,
        actor: &str,
        command: &Command,
    ) -> Option<String> {
        if !changes_for_user(command)
            || !self.nmk_preparing(index, actor)
            || self.nmk_user_turn(index, actor)
        {
            return None;
        }
        let granted = matches!(
            command,
            Command::Submit {
                kind: NmkTaskKind::Development,
                ..
            }
        ) && self.slots[index].data.nmk.submit_grant(actor).is_some();
        (!granted).then(|| PREPARE_REFUSAL.to_owned())
    }

    /// Whether a command of `actor` waits for the provider's record before the prepare check:
    /// the user may have steered a message into the prepare turn. Example: `spec edit` in a
    /// prepare turn -> true; outside one -> false.
    pub(super) fn nmk_prepare_guarded(&self, index: usize, actor: &str, command: &Command) -> bool {
        NmkRole::of(actor) == Some(NmkRole::N)
            && changes_for_user(command)
            && self.nmk_preparing(index, actor)
    }
}
