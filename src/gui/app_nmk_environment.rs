//! Pause all execution in a workspace when its shared environment fails.

use super::*;
use crate::gui::file_sink::now_ms;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::{NmkEnvironmentPause, NmkResumeNote};

/// Error shared by dispatch and new PTY requests while confirmation is pending.
pub(super) const PAUSED: &str = "NMK is paused pending workspace environment confirmation";

/// Longest an agent that paused the workspace itself (`halt`) keeps running to finish its
/// turn, for providers whose turn end is never reported. Example: Codex Ready -> stops sooner.
const HALT_GRACE: Duration = Duration::from_secs(60);

impl GsdvGuiApp {
    /// Revoke this workspace's live generations. Example: an ENOSPC report from K2 stops all K.
    /// `initiator` is an agent whose own command paused the workspace (`halt`): it keeps
    /// running until its turn ends, so the command result reaches its transcript.
    pub(in crate::gui::app) fn pause_nmk_environment(
        &mut self,
        index: usize,
        manager: &str,
        actor: &str,
        reason: &str,
        initiator: Option<&str>,
    ) {
        let workspace = &mut self.workspaces[index];
        if workspace.nmk.environment_pause.is_some() {
            return;
        }
        let view = self.nmk_views.entry(workspace.path.clone()).or_default();
        view.active_manager = Some(manager.to_owned());
        view.selected = None;
        // Removing each live generation aborts its delivery queue and shuts down its PTY.
        // Late spawn results are rejected by the same generation check as a normal Stop.
        let mut live = std::mem::take(&mut view.live);
        let kept = initiator.and_then(|id| live.remove_entry(id));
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
        });
        crate::gui::nmk_journal::record(
            &workspace.path,
            "pause",
            serde_json::json!({"by": actor, "manager": manager, "reason": reason,
                "draining": initiator}),
        );
        // Pausing is for damage control: detached test runners and servers stop as well
        // (the draining initiator's keep running with it until its turn ends).
        self.nmk_reap(index, None);
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Stop the agent that paused the workspace once its turn is over or its grace ran out.
    /// Example: m1 ran `halt`, its Codex title turns Ready -> m1 and its processes stop.
    pub(in crate::gui::app) fn nmk_finish_halt(&mut self, index: usize, turn_ended: Option<&str>) {
        let path = self.workspaces[index].path.clone();
        let Some(view) = self.nmk_views.get_mut(&path) else {
            return;
        };
        let Some((id, deadline)) = view.halting.clone() else {
            return;
        };
        if turn_ended != Some(id.as_str()) && Instant::now() < deadline {
            return;
        }
        view.halting = None;
        if self.workspaces[index].nmk.environment_pause.is_none() {
            // Resumed before the turn ended: the agent simply keeps working.
            return;
        }
        self.stop_nmk_node(index, &id);
        self.nmk_reap(index, Some(&id));
        if let Some(view) = self.nmk_views.get_mut(&path) {
            view.statuses.insert(id, PAUSED.into());
        }
        self.mark_render_dirty();
    }

    /// The user's own pause from a node menu, e.g. disk at 13 GB -> stop everything now.
    pub(super) fn pause_nmk_by_user(&mut self, index: usize) -> Result<(), String> {
        let state = &self.workspaces[index].nmk;
        if state.environment_pause.is_some() {
            return Err("NMK is already paused".into());
        }
        let path = &self.workspaces[index].path;
        let manager = self
            .nmk_views
            .get(path)
            .and_then(|view| view.active_manager.clone())
            .filter(|id| state.managers.contains_key(id))
            .or_else(|| state.managers.keys().next().cloned())
            .unwrap_or_else(|| "m1".into());
        self.pause_nmk_environment(index, &manager, "user", "Paused by the user", None);
        Ok(())
    }

    /// A failed shared snapshot writer affects every NMK workbench on this store.
    /// Example: one ENOSPC pauses two open NMK workspaces.
    pub(in crate::gui::app) fn pause_nmk_for_store_failure(&mut self, error: &str) {
        for index in 0..self.workspaces.len() {
            if self.workspaces[index].nmk.enabled {
                self.pause_nmk_environment(index, "m1", "workspace store", error, None);
            }
        }
    }

    /// Pause on any write failure caused by a full disk: provider delivery, worktree or merge.
    /// Example: Codex SQLite FULL, or git "No space left on device" -> workspace paused.
    pub(in crate::gui::app) fn pause_nmk_for_delivery_failure(
        &mut self,
        path: &Path,
        actor: &str,
        error: &str,
    ) {
        if !crate::gui::nmk_guard::is_disk_full(error) {
            return;
        }
        let Some(index) = self
            .workspaces
            .iter()
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let nmk = &self.workspaces[index].nmk;
        let manager = nmk
            .workers
            .get(actor)
            .map(|worker| worker.manager.as_str())
            .or_else(|| nmk.managers.contains_key(actor).then_some(actor))
            .unwrap_or_else(|| nmk.manager_for(actor))
            .to_owned();
        self.pause_nmk_environment(index, &manager, actor, error, None);
    }

    /// Resume after a user clicks the owning M's action. Every agent the pause stopped learns
    /// when, by whom and why it happened, once: in its recovery summary when gsdv restarts it,
    /// or as a message when it is still running. Example: m1 halted -> "do not halt again".
    pub(super) fn resume_nmk_environment(
        &mut self,
        index: usize,
        manager: &str,
    ) -> Result<(), String> {
        if *self.workspace_store_paused.borrow() {
            return Err(crate::gui::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        let workspace = &mut self.workspaces[index];
        if workspace
            .nmk
            .environment_pause
            .as_ref()
            .is_none_or(|pause| pause.manager != manager)
        {
            return Err("This manager has no pending environment confirmation".into());
        }
        let pause = workspace.nmk.environment_pause.take().unwrap();
        let state = &workspace.nmk;
        // Ms and Ks only: N never halts and gets no recovery summary. A pause from an older
        // store has no stopped list; its reporter and confirming M still need to know.
        let pending = pause
            .stopped
            .iter()
            .chain([&pause.reported_by, &pause.manager])
            .filter(|id| state.managers.contains_key(*id) || state.workers.contains_key(*id))
            .cloned()
            .collect();
        let mut note = NmkResumeNote {
            pause,
            resumed_at: now_ms(),
            pending,
        };
        crate::gui::nmk_journal::record(
            &workspace.path,
            "resume",
            serde_json::json!({"manager": manager, "notify": note.pending}),
        );
        let path = workspace.path.clone();
        if let Some(view) = self.nmk_views.get_mut(&path) {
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
        for id in &running {
            note.pending.remove(id);
        }
        self.workspaces[index].nmk.resume_note = (!note.pending.is_empty()).then_some(note);
        for id in running {
            // Not deduplicated: each resume is news.
            let entry = MailEntry {
                dedupe: false,
                ..MailEntry::new(None, format!("[NMK workspace resumed]\n{text}"))
            };
            self.nmk_notify(index, &id, None, entry);
        }
        self.mark_workspace_store_dirty();
        if index == self.active_workspace() {
            self.enter_nmk_workspace();
        }
        Ok(())
    }
}
