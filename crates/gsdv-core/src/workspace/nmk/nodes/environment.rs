//! Pause all execution in a workspace when its shared environment fails.

use super::*;
use crate::file_sink::now_ms;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{
    FIRST_MANAGER, NmkEnvironmentPause, NmkResumeNote, NmkRole, STORE_ACTOR, USER_ACTOR,
};

/// Error shared by dispatch and new PTY requests while confirmation is pending.
pub(super) const PAUSED: &str = "NMK is paused pending workspace environment confirmation";

/// Longest an agent that paused the workspace itself (`halt`) keeps running to finish its
/// turn, for providers whose turn end is never reported. Example: Codex Ready -> stops sooner.
const HALT_GRACE: Duration = Duration::from_secs(60);
impl WorkspaceRuntime {
    /// Revoke this workspace's live generations. Example: an ENOSPC report from K2 stops all K.
    /// `initiator` is an agent whose own command paused the workspace (`halt`): it keeps
    /// running until its turn ends, so the command result reaches its transcript.
    pub(in crate::workspace::nmk) fn pause_nmk_environment(
        &mut self,
        index: usize,
        manager: &str,
        actor: &str,
        reason: &str,
        initiator: Option<&str>,
    ) {
        let slot = &mut self.slots[index];
        let (workspace, view) = (&mut slot.data, slot.nmk.get_or_insert_default());
        if workspace.nmk.environment_pause.is_some() {
            return;
        }
        view.active_manager = Some(manager.to_owned());
        // An open N conversation stays on screen; an M or K terminal closes with its process.
        if view
            .selected
            .as_deref()
            .is_some_and(|id| NmkRole::of(id) != Some(NmkRole::N))
        {
            view.selected = None;
        }
        // Removing each live generation aborts its delivery queue and shuts down its PTY.
        // Late spawn results are rejected by the same generation check as a normal Stop.
        let mut live = std::mem::take(&mut view.live);
        let kept = initiator.and_then(|id| live.remove_entry(id));
        // N keeps running: it only acts on the user's input in the shared checkout, so
        // stopping it protects nothing and would cut the user's conversation mid-turn (I-28).
        // It is told instead, once its current turn is over.
        let requirements: Vec<String> = live
            .keys()
            .filter(|id| NmkRole::of(id) == Some(NmkRole::N))
            .cloned()
            .collect();
        for id in &requirements {
            if let Some(node) = live.remove(id) {
                view.live.insert(id.clone(), node);
            }
        }
        let mut stopped: Vec<String> = live.into_keys().collect();
        for id in &stopped {
            view.statuses.insert(id.clone(), PAUSED.into());
        }
        if let Some((id, node)) = kept {
            stopped.push(id.clone());
            view.halting = Some((id.clone(), Instant::now() + HALT_GRACE));
            view.live.insert(id, node);
        }
        // Everything stopped: the next resume brings every K with open work back.
        view.resumed = false;
        workspace.nmk.environment_pause = Some(NmkEnvironmentPause {
            manager: manager.to_owned(),
            reported_by: actor.to_owned(),
            reason: reason.chars().take(2000).collect(),
            at: now_ms(),
            stopped,
            informed: requirements.clone(),
        });
        crate::nmk_journal::record(
            &workspace.path,
            NmkEvent::Pause,
            serde_json::json!({"by": actor, "manager": manager, "reason": reason,
                "draining": initiator, "informed": requirements}),
        );
        let text = workspace
            .nmk
            .environment_pause
            .as_ref()
            .map(|pause| pause.requirement_text())
            .unwrap_or_default();
        for id in &requirements {
            self.nmk_notify_news(index, id, text.clone());
        }
        // Pausing is for damage control: detached test runners and servers stop as well
        // (the draining initiator's keep running with it until its turn ends; N's stay).
        self.nmk_reap(index, None);
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Stop the agent that paused the workspace once its turn is over or its grace ran out.
    /// Example: m1 ran `halt`, its Codex title turns Ready -> m1 and its processes stop.
    pub(in crate::workspace::nmk) fn nmk_finish_halt(
        &mut self,
        index: usize,
        turn_ended: Option<&str>,
    ) {
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.nmk_view_mut(&path) else {
            return;
        };
        let Some((id, deadline)) = view.halting.clone() else {
            return;
        };
        if turn_ended != Some(id.as_str()) && Instant::now() < deadline {
            return;
        }
        view.halting = None;
        if self.slots[index].data.nmk.environment_pause.is_none() {
            // Resumed before the turn ended: the agent simply keeps working.
            return;
        }
        self.stop_nmk_node(index, &id);
        self.nmk_reap(index, Some(&id));
        if let Some(view) = self.nmk_view_mut(&path) {
            view.statuses.insert(id, PAUSED.into());
        }
        self.mark_render_dirty();
    }

    /// Queue a pause or resume note; never deduplicated (each pause is news) and
    /// delivered when its turn is over, e.g. n-root mid-reply -> after the reply.
    pub(in crate::workspace::nmk) fn nmk_notify_news(
        &mut self,
        index: usize,
        id: &str,
        text: String,
    ) {
        let entry = MailEntry {
            dedupe: false,
            ..MailEntry::new(None, text)
        };
        self.nmk_notify(index, id, None, entry);
    }

    /// The user's 「全部新会话」: stop every NMK agent, forget all saved sessions, then start the
    /// agents with open work again (M, its Ks), each in a new session with its recovery summary.
    /// Example: m1, n-i-x and 10 Ks running -> all stopped; m1 and the Ks start fresh.
    pub(in crate::workspace::nmk) fn nmk_fresh_sessions(&mut self, index: usize) {
        let running: Vec<String> = self.slots[index]
            .nmk
            .as_ref()
            .map(|view| view.live.keys().cloned().collect())
            .unwrap_or_default();
        for id in &running {
            self.stop_nmk_node(index, id);
        }
        let forgotten = self.slots[index].data.nmk.forget_sessions();
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        crate::nmk_journal::record(
            &self.slots[index].data.path,
            crate::nmk_journal::NmkEvent::Stop,
            serde_json::json!({"reason": "fresh sessions", "stopped": running, "forgotten": forgotten}),
        );
        // Like a full stop for new settings: the agents with open work start again, each in a
        // new session (none is saved any more), with their recovery summary.
        let view = self.slots[index].nmk.get_or_insert_default();
        view.live.clear();
        view.statuses.clear();
        view.resumed = false;
        self.resume_nmk_workspace(index);
        self.mark_render_dirty();
    }

    /// The user's own pause from a node menu, e.g. disk at 13 GB -> stop everything now.
    pub(in crate::workspace::nmk) fn pause_nmk_by_user(
        &mut self,
        index: usize,
    ) -> Result<(), String> {
        if self.slots[index].data.nmk.environment_pause.is_some() {
            return Err("NMK is already paused".into());
        }
        let manager = self.nmk_pause_manager(index, None);
        self.pause_nmk_environment(index, &manager, USER_ACTOR, "Paused by the user", None);
        Ok(())
    }

    /// The M a pause is recorded under (the one choice for every pause source): the M of the
    /// agent that caused it (a K's M, an M itself), else the M open on screen, else the first.
    /// Only the record: the pause is the workspace's, and any M's tab resumes it.
    /// Example: k4 of m2 reports ENOSPC -> "m2"; the disk guard with M2's tab open -> "m2";
    /// a store failure with no tab open -> "m1".
    pub(in crate::workspace::nmk) fn nmk_pause_manager(
        &self,
        index: usize,
        actor: Option<&str>,
    ) -> String {
        let state = &self.slots[index].data.nmk;
        let own = actor.and_then(|actor| {
            state
                .workers
                .get(actor)
                .map(|worker| worker.manager.clone())
                .or_else(|| state.managers.contains_key(actor).then(|| actor.to_owned()))
        });
        own.or_else(|| {
            self.nmk_view(&self.slots[index].data.path)
                .and_then(|view| view.active_manager.clone())
                .filter(|id| state.managers.contains_key(id))
        })
        .or_else(|| state.managers.keys().next().cloned())
        .unwrap_or_else(|| FIRST_MANAGER.into())
    }

    /// A failed shared snapshot writer affects every NMK workbench on this store.
    /// Example: one ENOSPC pauses two open NMK workspaces.
    pub fn pause_nmk_for_store_failure(&mut self, error: &str) {
        for index in 0..self.slots.len() {
            if self.slots[index].nmk.as_ref().map(WorkspaceNodes::engine)
                == Some(crate::workspace::nmk_entry::EngineStage::Ready)
            {
                let manager = self.nmk_pause_manager(index, None);
                self.pause_nmk_environment(index, &manager, STORE_ACTOR, error, None);
            }
        }
    }

    /// Pause on any write failure caused by a full disk: provider delivery, worktree or merge.
    /// Example: Codex SQLite FULL, or git "No space left on device" -> workspace paused.
    pub(in crate::workspace::nmk) fn pause_nmk_for_delivery_failure(
        &mut self,
        path: &Path,
        actor: &str,
        error: &str,
    ) {
        if !crate::nmk_guard::is_disk_full(error) {
            return;
        }
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let manager = self.nmk_pause_manager(index, Some(actor));
        self.pause_nmk_environment(index, &manager, actor, error, None);
    }

    /// Resume after a user confirms recovery on any M's tab (the pause is the workspace's).
    /// Every agent the pause stopped learns when, by whom and why it happened, once: in its
    /// recovery summary when gsdv restarts it, or as a message when it is still running.
    /// Changes whose intent a spec load gave them during the pause go to their M now.
    /// Example: m1 halted, confirmed on M2's tab -> resumed, m1 reads "do not halt again".
    pub(in crate::workspace::nmk) fn resume_nmk_environment(
        &mut self,
        index: usize,
        manager: &str,
    ) -> Result<(), String> {
        if *self.workspace_store_paused.borrow() {
            return Err(crate::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        let workspace = &mut self.slots[index].data;
        if workspace.nmk.environment_pause.is_none()
            || !workspace.nmk.managers.contains_key(manager)
        {
            return Err("There is no pending environment confirmation".into());
        }
        let pause = workspace.nmk.environment_pause.take().unwrap();
        let state = &workspace.nmk;
        // Every M and K it stopped, and every N it was told to. A pause from an older store
        // has no stopped list; its reporter and confirming M still need to know.
        let pending = pause
            .stopped
            .iter()
            .chain([&pause.reported_by, &pause.manager])
            .filter(|id| state.managers.contains_key(*id) || state.workers.contains_key(*id))
            .chain(&pause.informed)
            .cloned()
            .collect();
        let mut note = NmkResumeNote {
            pause,
            resumed_at: now_ms(),
            pending,
        };
        crate::nmk_journal::record(
            &workspace.path,
            NmkEvent::Resume,
            serde_json::json!({"manager": manager, "notify": note.pending}),
        );
        let path = workspace.path.clone();
        if let Some(view) = self.nmk_view_mut(&path) {
            // A still-draining initiator just carries on.
            view.halting = None;
        }
        let running: Vec<String> = note
            .pending
            .iter()
            .filter(|id| self.nmk_host_running(index, id))
            .cloned()
            .collect();
        let text = note.text();
        let requirement_text = note.requirement_text();
        for id in &running {
            note.pending.remove(id);
        }
        self.slots[index].data.nmk.resume_note = (!note.pending.is_empty()).then_some(note);
        for id in running {
            // Not deduplicated: each resume is news. N never halts, so it gets no halt advice.
            let text = if NmkRole::of(&id) == Some(NmkRole::N) {
                &requirement_text
            } else {
                &text
            };
            self.nmk_notify_news(index, &id, format!("[NMK workspace resumed]\n{text}"));
        }
        // Gate and landing runs recorded while paused start now (the resume below also starts
        // Ns waiting to prepare).
        self.nmk_verify_resume(index);
        // A load during the pause did not route held changes (`nmk_route_held` waits for this).
        self.nmk_route_held(index);
        self.mark_workspace_store_dirty();
        self.resume_nmk_workspace(index);
        Ok(())
    }
}
