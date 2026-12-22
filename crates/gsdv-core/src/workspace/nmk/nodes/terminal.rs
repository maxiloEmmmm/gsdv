//! Terminals of NMK agents: the PTY a launch opens, the turn state read from it (Codex title,
//! Claude hooks), exits, and the session each process registers.
use super::*;

/// Status of an agent whose process exited before its CLI session registered, followed by its
/// last output line; opening it again starts a new attempt.
const START_FAILED: &str = "agent 未就绪：启动失败";

impl WorkspaceRuntime {
    /// Whether any agent of the workspace at `index` is in a turn, e.g. for animation frames.
    pub fn nmk_has_busy_node(&self, index: usize) -> bool {
        self.slots
            .get(index)
            .and_then(|slot| slot.nmk.as_ref())
            .is_some_and(WorkspaceNodes::any_busy)
    }

    /// The terminal of an agent's process. Example: the UI draws m1's grid.
    pub fn nmk_host(&self, path: &Path, id: &str) -> Option<&WorkspaceTerminalHost> {
        self.nmk_view(path)?.live.get(id)?.host.as_ref()
    }

    /// The terminal of an agent's process, mutable. Example: the UI resizes n1's grid.
    pub fn nmk_host_mut(&mut self, path: &Path, id: &str) -> Option<&mut WorkspaceTerminalHost> {
        self.nmk_view_mut(path)?.live.get_mut(id)?.host.as_mut()
    }

    /// The agent's live process generation, so a reader can tell a restarted process from the
    /// old one. Example: m1 relaunched -> a new number; never started -> None.
    pub fn nmk_generation(&self, path: &Path, id: &str) -> Option<u128> {
        Some(self.nmk_view(path)?.live.get(id)?.generation)
    }

    /// A launch failure or exit status. Example: provider executable missing -> its error.
    pub fn nmk_terminal_status(&self, path: &Path, id: &str) -> Option<&str> {
        self.nmk_view(path)?.statuses.get(id).map(String::as_str)
    }

    /// Accept an asynchronous launch only if its generation is still live. Example: the
    /// workspace closed while the PTY opened -> the host is dropped.
    pub(in crate::workspace::nmk) fn nmk_terminal_spawned(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
        result: Result<WorkspaceTerminalHost, String>,
    ) {
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let Some(live) = view.live.get_mut(id).filter(|n| n.generation == generation) else {
            return;
        };
        match result {
            Ok(host) => {
                host.set_event_repaint_enabled(view.center.agent() == Some(id));
                live.host = Some(host);
                view.statuses.remove(id);
                self.nmk_terminal_changed(path, id, generation);
            }
            Err(error) => {
                view.live.remove(id);
                view.statuses.insert(id.to_owned(), error.clone());
                crate::nmk_journal::record(
                    path,
                    NmkEvent::Stop,
                    serde_json::json!({"agent": id, "reason": error}),
                );
                self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
            }
        }
        self.mark_render_dirty();
    }

    /// Read the turn state and exit of an agent's terminal after its output changed: a Codex
    /// run begun since the last read starts a turn, the title's run state ends it, an exit
    /// ends it and keeps the status. Example: Codex title Working -> busy; exit 1 before the
    /// session registered -> "agent 未就绪：启动失败：<last line>".
    pub(in crate::workspace::nmk) fn nmk_terminal_changed(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
    ) {
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let Some(node) = view.live.get_mut(id).filter(|n| n.generation == generation) else {
            return;
        };
        let mut busy = None;
        // Runs that began since the last read, e.g. 2 when "Ready, Working, Ready, Working"
        // arrived between two reads.
        let mut begun = 0;
        if let Some(host) = node.host.as_mut()
            && node.kind == AgentKind::Codex
        {
            let (starts, running) = host.codex_nmk_turns();
            begun = starts.saturating_sub(node.runs_seen);
            node.runs_seen = starts;
            busy = Some(running);
        }
        let was_busy = node.busy;
        let mut exited = None;
        if let Some(status) = node.host.as_ref().and_then(|h| h.exited_status_label()) {
            busy = Some(false);
            let shown = if node.session.is_some() {
                status.clone()
            } else {
                let last = node
                    .host
                    .as_ref()
                    .and_then(WorkspaceTerminalHost::last_output_line)
                    .unwrap_or_default();
                format!("{START_FAILED}：{last}（{status}）")
            };
            if view.statuses.get(id) != Some(&shown) {
                view.statuses.insert(id.to_owned(), shown);
                exited = Some(status);
            }
        }
        // Every run that began between two reads makes both its edges (each turn counts for the
        // spin breaker): the run in progress ended when the next began.
        if begun > 0 {
            if was_busy {
                self.nmk_set_busy(path, id, false);
            }
            for _ in 1..begun {
                self.nmk_set_busy(path, id, true);
                self.nmk_set_busy(path, id, false);
            }
            self.nmk_set_busy(path, id, true);
        }
        if let Some(busy) = busy {
            self.nmk_set_busy(path, id, busy);
        }
        if let Some(node) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|node| node.generation == generation)
        {
            node.release_input();
        }
        if let Some(status) = exited {
            crate::nmk_journal::record(
                path,
                NmkEvent::Stop,
                serde_json::json!({"agent": id, "exited": status}),
            );
            self.mark_render_dirty();
        }
    }

    /// Record a turn edge of an agent: journal it, hold the host awake while any agent works,
    /// feed an M's spin breaker, and at an M's idle check its nudge. Example: (/w, "m1", true)
    /// -> a `busy` row; (/w, "m1", false) with unread mail -> also a nudge.
    pub(in crate::workspace::nmk) fn nmk_set_busy(&mut self, path: &Path, id: &str, busy: bool) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(node) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        if node.busy == busy {
            return;
        }
        node.busy = busy;
        node.active_at = std::time::Instant::now();
        let event = if busy { NmkEvent::Busy } else { NmkEvent::Idle };
        crate::nmk_journal::record(path, event, serde_json::json!({"agent": id}));
        self.nmk_spin_edge(index, id, busy);
        if !busy {
            self.nmk_nudge_ready(index, id);
            // Until the lease gate passes only main dialogues run: a turn of one may have
            // written the workspace's own lease targets, which no load would look at.
            let gated = self.slots[index]
                .nmk
                .as_ref()
                .is_some_and(|view| !view.lease_gate.passed());
            if gated {
                self.workspace_env_sync(path);
            }
        }
        self.nmk_publish_awake();
        self.mark_render_dirty();
    }

    /// Record the CLI session a process reported (SessionStart hook) or ran its first command
    /// in (Codex `CODEX_THREAD_ID`): the process keeps it for this generation and the ledger
    /// for the next launch's resume. Example: (0, "m1", Codex, "0199…", "hook") -> m1 resumes
    /// thread 0199… next time.
    pub(in crate::workspace::nmk) fn nmk_register_session(
        &mut self,
        index: usize,
        id: &str,
        session: &str,
        via: &str,
    ) -> Result<(), String> {
        let path = self.slots[index].data.path.clone();
        let Some(node) = self
            .slots
            .get_mut(index)
            .and_then(|slot| slot.nmk.as_mut())
            .and_then(|view| view.live.get_mut(id))
        else {
            return Ok(());
        };
        if session.is_empty() || node.session.as_deref() == Some(session) {
            return Ok(());
        }
        node.session = Some(session.to_owned());
        node.unconnected = false;
        let (kind, provider) = (node.kind, node.provider.clone());
        // The Web session stream reads the conversation from this session's file.
        if let Some(host) = node.host.as_mut() {
            host.bind_session(kind, Some(session));
        }
        crate::nmk_journal::record(
            &path,
            NmkEvent::Session,
            serde_json::json!({"agent": id, "kind": kind.to_string(), "session": session, "via": via}),
        );
        self.nmk_ledger_mut(index)?
            .record_session(id, kind, session, &provider)
            .map_err(|error| error.to_string())?;
        self.mark_render_dirty();
        Ok(())
    }
}
