//! Prepare starts of N, derived from facts the runtime already owns; nothing here is stored.
//!
//! - Opened: the user opened the N's running process (clicked it, its `>_`, menu Start /
//!   Restart, a restart for its settings); `LiveNode::opened`, written only by
//!   [`WorkspaceRuntime::nmk_open`]. Scheduling only: the N leaves the cap and its digests lose
//!   the prepare note. Every N command takes effect at once, opened or not.
//! - Candidate: an N with no process, not stopped by the user, not held by the breaker, with
//!   a note from M waiting, or something in its inbox that it has not read yet.
//! - Preparing: an N the user has not opened, whose process runs, has not stalled before
//!   connecting, and whose first digest turn has not ended yet while it has something to read.
//!
//! The pump starts candidates in workflow order until [`MAX_PREPARING`] Ns are preparing. It
//! is scheduled (never run inside the caller) on every event that can change these facts, so a
//! gsdv restart, a pause or a stop needs no queue of its own.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::NmkRole;
use crate::nmk_socket::Command;
use serde_json::json;

/// Ns preparing at once, e.g. a fourth N with a new question waits until one of three is done.
const MAX_PREPARING: usize = 3;

/// The one line above every digest to an N gsdv started to work its inbox: the user has not
/// opened it, so nobody answers in this session (how to handle each item is in the skill).
const PREPARE_NOTE: &str = "[NMK prepare] 用户没打开这个会话：处理完就结束本轮。";

/// A spec command as (the node it names, the edit, the N's `--why`), or the command back when
/// it is not one. A fact names its scope and is its own feed line; a scaffold carries the
/// coordination node as written until the job resolves it.
/// Example: SpecEdit { node: "ffffff", old, new, why } -> Ok(("ffffff", Replace { old, new },
/// why)); Fact { text: "测试机：lab-b", scope: None } -> Ok(("", Fact { line }, Some(text)))
/// (the scope names the node).
pub(super) fn spec_command(
    command: Command,
) -> Result<(String, crate::nmk_spec::Edit, Option<String>), Command> {
    use crate::nmk_spec::Edit;
    Ok(match command {
        Command::SpecEdit {
            node,
            old,
            new,
            why,
        } => (node, Edit::Replace { old, new }, why),
        Command::SpecAddStep {
            task,
            title,
            body,
            why,
            coord: Some(see),
        } => (
            task,
            Edit::Scaffold {
                title,
                body,
                see,
                cite: String::new(),
                name: String::new(),
                intent: None,
            },
            why,
        ),
        Command::SpecAddStep {
            task,
            title,
            body,
            why,
            coord: None,
        } => (task, Edit::AddStep { title, body }, why),
        Command::SpecDrop { node, why } => (node, Edit::Drop, why),
        Command::Fact { text, scope } => (
            scope.unwrap_or_default(),
            Edit::Fact { line: text.clone() },
            Some(text),
        ),
        Command::SpecInit { repo, body, why } => (repo, Edit::Init { body }, why),
        Command::SpecAddProject {
            repo,
            name,
            body,
            why,
        } => (repo, Edit::AddProject { name, body }, why),
        Command::SpecAddTask {
            project,
            name,
            body,
            why,
        } => (project, Edit::AddTask { name, body }, why),
        command => return Err(command),
    })
}

/// A digest with the prepare note on the line above it, e.g. "[NMK digest …]" ->
/// "[NMK prepare] …\n[NMK digest …]".
pub(super) fn with_prepare_note(digest: String) -> String {
    format!("{PREPARE_NOTE}\n{digest}")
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

    /// The user opened `id`'s running process (clicked it, its `>_`, menu Start / Restart, a
    /// settings restart): it no longer takes a prepare slot and an earlier failed start no
    /// longer holds it back. Only Ns are tracked. Example: n-e prepared by gsdv, user clicks it -> `prepare opened`, pump.
    pub(super) fn nmk_open(&mut self, index: usize, id: &str) {
        if NmkRole::of(id) != Some(NmkRole::N) {
            return;
        }
        let path = self.slots[index].data.path.clone();
        let Some(live) = self.nmk_live_mut(&path, id) else {
            return;
        };
        if std::mem::replace(&mut live.opened, true) {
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

    /// Whether `id` counts against the prepare cap: an N the user has not opened whose process
    /// runs, has not stalled, has not ended its first digest turn, and has
    /// something to read or is at it.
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
            && !live.opened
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
    /// again), not stopped by the user, not held by the breaker, with a note from M waiting, or
    /// with something in its inbox (`awaiting`) and something it has not read.
    /// Example: n-b with escalation d3 never delivered to it -> true; the same N after it read
    /// d3 in an earlier session -> false; n-i-x with m2's `tell` waiting -> true.
    fn nmk_prepare_candidate(&self, index: usize, id: &str, awaiting: &BTreeSet<&str>) -> bool {
        let state = &self.slots[index].data.nmk;
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return false;
        };
        if view.live.contains_key(id)
            || view.start_failed.contains(id)
            || state.agent_config(id).stopped
            || state.unhealthy.contains_key(id)
        {
            return false;
        }
        let mailbox = view.mailboxes.get(id);
        // M's note starts its intent's N by itself; other mail waits for an inbox item.
        if mailbox.is_some_and(crate::nmk_mailbox::Mailbox::starts) {
            return true;
        }
        awaiting.contains(id)
            && (mailbox.is_some_and(crate::nmk_mailbox::Mailbox::has_pending)
                || crate::nmk_digest::requirement_backlog(state, id)
                    .iter()
                    .any(|entry| !state.was_delivered(id, entry.hash)))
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
        // News (an upgrade note, an auto-acceptance) waits for the N's next start; only its
        // inbox starts it.
        let awaiting = crate::nmk_replies::inbox_owners(&slot.data.nmk);
        let starts: Vec<String> = view
            .requirements
            .iter()
            .filter(|node| crate::nmk_model::is_n_agent(&node.id))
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
}
