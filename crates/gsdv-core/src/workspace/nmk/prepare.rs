//! Prepare starts of N, derived from facts the runtime already owns; nothing here is stored.
//!
//! - Opened: the user opened the N's running process (clicked it, its `>_`, menu Start /
//!   Restart, a restart for its settings); `LiveNode::opened`, written only by
//!   [`WorkspaceRuntime::nmk_open`]. Scheduling only: the N starts at once and leaves the cap.
//! - Attended: the user has typed into the N's running process (a line sent with Enter, a
//!   quick reply, `done`); `LiveNode::attended`, written only by
//!   [`WorkspaceRuntime::nmk_attend`]. Both end with the process. Opening is not consent: while
//!   an N is not attended, nothing it does takes effect on the user's behalf: a command that
//!   would (a spec write, a message, a withdrawal, a start, a submit, a discard) becomes a
//!   draft in the same queue as its answers and verdicts, and the user's one `done` runs them
//!   all ([`WorkspaceRuntime::nmk_unattended_draft`]); every digest opens with the prepare note.
//! - Candidate: an N with no process, not stopped by the user, not held by the breaker, with an
//!   item awaiting the user that it has not read yet (drafts do not count).
//! - Preparing: an N the user neither opened nor typed into, whose process runs, has not
//!   stalled before connecting, and whose first digest turn has not ended yet while it has
//!   something to read.
//!
//! The pump starts candidates in workflow order until [`MAX_PREPARING`] Ns are preparing. It
//! is scheduled (never run inside the caller) on every event that can change these facts, so a
//! gsdv restart, a pause or a stop needs no queue of its own.
use super::draft::Action;
use super::spec::SpecActor;
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkDecisionKind, NmkRole, NmkTaskKind};
use crate::nmk_socket::Command;
use serde_json::json;

/// Ns preparing at once, e.g. a fourth N with a new question waits until one of three is done.
const MAX_PREPARING: usize = 3;

/// The head of every digest to an N the user has not typed into yet (gsdv started it, or the
/// user only opened it).
const PREPARE_NOTE: &str = "[NMK prepare] 用户在这个会话里还没说过话：读相关文档，逐项分析，把你提议的全部改动照常用命令做出来（`spec edit` / `add-step`、`amend`、`answer`、`accept` / `return`、`request`、`notify` …）：用户说话之前它们都不生效，只进入待发出，用户输入一次 `done` 后 gsdv 按顺序执行（规格修改最先，其次 amend，再发消息与结论）。最后用一条消息讲清：谁问了什么（ID 放括号里）、你的提议和理由，然后「确认就输入 done（会：…）」。不要让用户先输入别的。";

/// What an unattended N's command becomes instead of taking effect: a draft now, or a spec
/// write that is first checked against its spec branch in the background.
pub(super) enum Deferred {
    /// A draft to queue now.
    Draft(Action),
    /// An authorized spec edit to check, then draft; with the node as the N wrote it and the
    /// jobs of its spec drafts queued before it in the same repository (checked on top of them).
    Spec(super::spec::Job, String, Vec<super::spec::Job>),
}

/// A spec command as (the node it names, the edit), or the command back when it is not one.
/// Example: SpecEdit { node: "ffffff", old, new } -> Ok(("ffffff", Replace { old, new })).
pub(super) fn spec_command(command: Command) -> Result<(String, crate::nmk_spec::Edit), Command> {
    use crate::nmk_spec::Edit;
    Ok(match command {
        Command::SpecEdit { node, old, new } => (node, Edit::Replace { old, new }),
        Command::SpecAddStep { task, title, body } => (task, Edit::AddStep { title, body }),
        Command::SpecInit { repo, body } => (repo, Edit::Init { body }),
        Command::SpecAddProject { repo, name, body } => (repo, Edit::AddProject { name, body }),
        Command::SpecAddTask {
            project,
            name,
            body,
        } => (project, Edit::AddTask { name, body }),
        command => return Err(command),
    })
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

    /// The user opened `id`'s running process (clicked it, its `>_`, menu Start / Restart, a
    /// settings restart): it no longer takes a prepare slot and an earlier failed start no
    /// longer holds it back. Its turns still draft until the user types into it. Only Ns are
    /// tracked. Example: n-e prepared by gsdv, user clicks it -> `prepare opened`, pump.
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

    /// The user sent a line to `id`'s running process: its turns act for the user from now on
    /// (no prepare note, no drafts beyond answers and verdicts) and it no longer takes a prepare
    /// slot. Only Ns are tracked. Example: n-e opened, user types "看看" + Enter ->
    /// `prepare attended`, pump; its next `spec edit` commits.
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
        nmk_journal::record(
            &path,
            NmkEvent::Prepare,
            json!({"agent": id, "state": "attended"}),
        );
        self.nmk_prepare_soon(index);
    }

    /// Whether `id` counts against the prepare cap: an N the user neither opened nor typed into
    /// whose process runs, has not stalled, has not ended its first digest turn, and has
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

    /// What an N the user has not typed into does instead of a command that would take effect
    /// at once on the user's behalf: the same command as a draft for the user's `done`, checked
    /// now as far as it can be (the node it names, who may send it, a spec edit against the
    /// spec branch). `Err(command)` gives the command back to run as usual: an attended N, a
    /// read, a command that drafts anyway, a step's development submit under its permission
    /// (O-46). Example: unattended n-a `spec edit ffffff` -> Ok(Spec(job, "ffffff")); `request
    /// n-ws TEXT` -> Ok(Draft(Request { node: "n-ws", … })); `accept c3 1` -> Err(command).
    pub(super) fn nmk_unattended_draft(
        &self,
        index: usize,
        actor: &str,
        command: Command,
    ) -> Result<Result<Deferred, Command>, String> {
        let attended = NmkRole::of(actor) != Some(NmkRole::N)
            || self
                .nmk_view(&self.slots[index].data.path)
                .and_then(|view| view.live.get(actor))
                .is_none_or(|live| live.attended);
        if attended {
            return Ok(Err(command));
        }
        // Nodes its queued drafts will create may be named already (a step into a new task, a
        // handoff of a new step).
        let state = &self.slots[index].data.nmk;
        let planned = crate::nmk_draft::planned(state, actor, self.nmk_requirements(index));
        let command = match spec_command(command) {
            Ok((named, edit)) => {
                let job =
                    self.nmk_spec_job(index, SpecActor::Node(actor), &named, edit, &planned)?;
                let earlier = self.nmk_queued_spec_jobs(index, actor, &planned, job.rel())?;
                return Ok(Ok(Deferred::Spec(job, named, earlier)));
            }
            Err(command) => command,
        };
        let local = |id: &str| {
            state
                .decisions
                .get(id)
                .is_some_and(|decision| decision.kind == NmkDecisionKind::LocalQuestion)
        };
        let action = match command {
            // Its own local question is answered at once otherwise; now `done` answers it.
            Command::Answer { id, text } if local(&id) => Action::Answer { decision: id, text },
            Command::Request { node, text } => Action::Request {
                node: self.nmk_request_target(index, actor, &node)?,
                text,
            },
            Command::Notify { text, to } => {
                self.nmk_notify_targets(index, actor, &text, &to)?;
                Action::Notify { text, to }
            }
            Command::Handoff { node, text } => Action::Handoff {
                node: self.nmk_handoff_target(index, actor, &node, &text, &planned)?,
                text,
            },
            Command::HandoffWithdraw { node } => Action::HandoffWithdraw {
                node: self.nmk_node_target(index, &node)?,
            },
            Command::Withdraw {
                decision_id,
                reason,
            } => Action::Withdraw {
                decision: decision_id,
                reason,
            },
            Command::StartSteps { parts } => Action::StartSteps { parts },
            // The user started this step earlier (O-46): its permission is the user's.
            Command::Submit {
                kind: NmkTaskKind::Development,
                ..
            } if state.submit_grant(actor).is_some() => return Ok(Err(command)),
            Command::Submit { kind, text } => {
                self.nmk_submit_source(index, actor, kind)?;
                Action::Submit { kind, text }
            }
            Command::Discard { target } => Action::Discard { target },
            // It hides a question from the user: checked now, attached by the user's `done`.
            Command::DependDecision { decision_id, waits } => {
                super::dispatch::wait::decision_wait_targets(state, actor, &decision_id, &waits)?;
                Action::Depend {
                    decision: decision_id,
                    waits,
                }
            }
            // It ends a change for good: checked now, run by the user's `done`.
            Command::Cancel { change_id, reason } => {
                crate::nmk_cancel::check(state, actor, &change_id, &reason)?;
                Action::Cancel {
                    change: change_id,
                    reason,
                }
            }
            command => return Ok(Err(command)),
        };
        Ok(Ok(Deferred::Draft(action)))
    }
}
