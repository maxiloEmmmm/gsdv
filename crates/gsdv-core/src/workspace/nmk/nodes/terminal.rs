//! Interactive terminal ownership for individual NMK nodes.
use super::*;
use crate::nmk_journal::NmkEvent;

/// Codex's own name for its default model provider (what "" resolves to).
const CODEX_DEFAULT_PROVIDER: &str = "openai";

/// Keyboard input received during an asynchronous PTY launch.
pub(super) enum NodeInput {
    /// Bytes produced by the frontend's native key encoder.
    Keys(Vec<u8>),
    /// Literal paste text to encode using the child's terminal mode.
    Paste(String),
}
impl NodeInput {
    /// Write a queued event. Example: paste is encoded only after the PTY exists.
    fn write(self, host: &mut WorkspaceTerminalHost) {
        match self {
            Self::Keys(bytes) => host.write_bytes(&bytes),
            Self::Paste(text) => host.paste_text(&text),
        }
    }
}
impl WorkspaceRuntime {
    /// Return the runtime busy flag for a graph node, e.g. unopened K -> false.
    pub fn nmk_node_busy(&self, path: &Path, id: &str) -> bool {
        self.nmk_views
            .get(path)
            .and_then(|view| view.live.get(id))
            .is_some_and(|node| node.busy)
    }

    /// Check if the active NMK view needs animation frames, e.g. an unopened pane has no running turn.
    pub fn nmk_has_busy_node(&self, index: usize) -> bool {
        self.workspaces
            .get(index)
            .and_then(|workspace| self.nmk_views.get(&workspace.path))
            .is_some_and(|view| view.live.values().any(|node| node.busy))
    }

    /// Apply an authenticated Claude turn signal. Example: Stop clears its busy marker.
    pub(in crate::workspace::nmk) fn nmk_claude_activity(
        &mut self,
        path: &Path,
        id: &str,
        busy: bool,
    ) {
        if self
            .nmk_views
            .get(path)
            .and_then(|view| view.live.get(id))
            .is_some_and(|node| node.kind == AgentKind::Claude)
        {
            self.nmk_set_busy(path, id, busy);
        }
    }

    /// Get the same node grid used by both frontends. Example: K1 -> M -> K1 retains its output.
    pub fn nmk_host(&self, path: &Path, id: &str) -> Option<&WorkspaceTerminalHost> {
        self.nmk_views.get(path)?.live.get(id)?.host.as_ref()
    }

    /// Get a node's interactive terminal. Example: the UI resizes a selected K's grid.
    pub fn nmk_host_mut(&mut self, path: &Path, id: &str) -> Option<&mut WorkspaceTerminalHost> {
        self.nmk_views
            .get_mut(path)?
            .live
            .get_mut(id)?
            .host
            .as_mut()
    }

    /// Inspect a launch failure or exit status. Example: provider executable missing.
    pub fn nmk_terminal_status(&self, path: &Path, id: &str) -> Option<&str> {
        self.nmk_views
            .get(path)?
            .statuses
            .get(id)
            .map(String::as_str)
    }

    /// A node counts as running while the OS is opening its PTY. Example: disable a duplicate Start.
    pub fn nmk_host_running(&self, index: usize, id: &str) -> bool {
        self.workspaces
            .get(index)
            .and_then(|w| self.nmk_views.get(&w.path))
            .and_then(|v| v.live.get(id))
            .is_some_and(|node| node.host.as_ref().is_none_or(|h| !h.has_exited()))
    }

    /// Resolve an older thread before the PTY opens, e.g. pin B while the rollout belongs to A.
    pub(in crate::workspace::nmk) fn nmk_session_provider(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
        found: Option<String>,
        configured: String,
    ) -> Option<(String, Option<String>)> {
        let node = self
            .nmk_views
            .get_mut(path)?
            .live
            .get_mut(id)
            .filter(|node| node.generation == generation)?;
        let ws = self.workspaces.iter_mut().find(|ws| ws.path == path)?;
        if let Some(owner) = found.as_deref() {
            ws.nmk.record_session_provider(id, node.kind, owner);
        }
        let pinned = ws.nmk.agent_config(id).model_provider.is_some();
        let provider = if pinned {
            ws.nmk.select_codex_session(id, &configured);
            configured.clone()
        } else {
            found.unwrap_or_else(|| configured.clone())
        };
        node.provider.clone_from(&provider);
        let session = ws.nmk.session(id, node.kind).map(str::to_owned);
        self.mark_workspace_store_dirty();
        if provider != configured && !(configured.is_empty() && provider == CODEX_DEFAULT_PROVIDER)
        {
            crate::nmk_journal::record(
                path,
                NmkEvent::SessionProvider,
                serde_json::json!({"agent": id,"session_provider":provider,"configured":configured,"source":"rollout"}),
            );
            self.push_toast(
                super::session_provider_notice(id, &provider, &configured),
                ToastLevel::Warning,
            );
        }
        Some((provider, session))
    }

    /// Revoke a capability before its host is dropped. Example: an old hook cannot bind a restarted node.
    pub(in crate::workspace::nmk) fn stop_nmk_node(&mut self, index: usize, id: &str) {
        if let Some(view) = self
            .workspaces
            .get(index)
            .and_then(|w| self.nmk_views.get_mut(&w.path))
        {
            if let Some(mailbox) = view.mailboxes.get_mut(id) {
                mailbox.cancel_development_request();
            }
            if view.live.remove(id).is_some() {
                let path = &self.workspaces[index].path;
                crate::nmk_journal::record(path, NmkEvent::Stop, serde_json::json!({"agent": id}));
            }
            view.statuses.insert(id.to_owned(), "Stopped".into());
        }
    }

    /// Route native keyboard bytes, e.g. retain a function key while the terminal starts.
    pub fn nmk_write_input(&mut self, path: &Path, id: &str, kind: AgentKind, bytes: Vec<u8>) {
        self.queue_nmk_input(path, id, kind, NodeInput::Keys(bytes));
    }

    /// Route pasted text, e.g. multiple lines in a bracketed paste.
    pub fn nmk_paste(&mut self, path: &Path, id: &str, kind: AgentKind, text: String) {
        self.queue_nmk_input(path, id, kind, NodeInput::Paste(text));
    }

    /// Keep startup input in arrival order. Example: a paste followed by Enter reaches the same provider.
    fn queue_nmk_input(&mut self, path: &Path, id: &str, kind: AgentKind, input: NodeInput) {
        let Some(_) = self
            .nmk_views
            .get(path)
            .and_then(|v| v.live.get(id))
            .filter(|n| n.kind == kind)
        else {
            return;
        };
        match &input {
            NodeInput::Keys(bytes) => self.nmk_observe_draft_input(path, id, kind, bytes, false),
            NodeInput::Paste(text) => {
                self.nmk_observe_draft_input(path, id, kind, text.as_bytes(), true)
            }
        }
        let Some(live) = self
            .nmk_views
            .get_mut(path)
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        if matches!(&input, NodeInput::Keys(bytes) if bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n')))
        {
            live.user_enter_at = Some(Instant::now());
        }
        if let Some(host) = &mut live.host {
            if !host.has_exited() {
                input.write(host)
            }
        } else {
            live.input.push(input)
        }
        // A human turn is new input, not a provider replay.
        self.nmk_user_input(path, id);
    }

    /// Accept an asynchronous launch only if its node generation is still live. Example: close workspace while starting.
    pub(in crate::workspace::nmk) fn nmk_terminal_spawned(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
        result: Result<WorkspaceTerminalHost, String>,
    ) {
        let Some(view) = self.nmk_views.get_mut(path) else {
            return;
        };
        let Some(live) = view.live.get_mut(id).filter(|n| n.generation == generation) else {
            return;
        };
        match result {
            Ok(mut host) => {
                for input in live.input.drain(..) {
                    input.write(&mut host)
                }
                host.set_event_repaint_enabled(view.selected.as_deref() == Some(id));
                live.host = Some(host);
                view.statuses.remove(id);
                self.nmk_terminal_changed(path, id, generation);
            }
            Err(error) => {
                view.live.remove(id);
                view.statuses.insert(id.to_owned(), error.clone());
                self.pause_nmk_for_delivery_failure(path, id, &error);
                self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
            }
        }
    }

    /// Retain final output and exit status until the next start. Example: Claude exits with code 1.
    pub(in crate::workspace::nmk) fn nmk_terminal_changed(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
    ) {
        let Some(view) = self.nmk_views.get_mut(path) else {
            return;
        };
        let Some(node) = view.live.get_mut(id).filter(|n| n.generation == generation) else {
            return;
        };
        let mut busy = None;
        if let Some(host) = node.host.as_mut() {
            host.flush_node_input();
            if node.kind == AgentKind::Codex {
                busy = Some(host.codex_nmk_turn_running());
            }
        }
        if let Some(status) = node.host.as_ref().and_then(|h| h.exited_status_label()) {
            busy = Some(false);
            // Exit can precede SessionStart, for example when directory trust is declined.
            // Release pending peer deliveries so the failure is visible to the operator.
            node.delivery.unavailable(format!("Agent exited: {status}"));
            view.statuses.insert(id.to_owned(), status);
        }
        if let Some(busy) = busy {
            self.nmk_set_busy(path, id, busy);
        }
    }

    /// Surface a delivery failure on its original node. Example: Claude inbox closed during a delivery.
    pub(in crate::workspace::nmk) fn nmk_terminal_error(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
        error: String,
    ) {
        let Some(view) = self.nmk_views.get_mut(path) else {
            return;
        };
        if view
            .live
            .get(id)
            .is_some_and(|n| n.generation == generation)
        {
            view.statuses.insert(id.to_owned(), error.clone());
            self.pause_nmk_for_delivery_failure(path, id, &error);
            self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
        }
    }

    /// Bind the live provider's peer endpoint and persist its resume ID. Example: Claude SessionStart includes an inbox.
    pub(in crate::workspace::nmk) fn nmk_register_session(
        &mut self,
        path: &Path,
        id: &str,
        token: &str,
        kind: AgentKind,
        session_id: &str,
        inbox: Option<&Path>,
    ) {
        let Some(node) = self
            .nmk_views
            .get_mut(path)
            .and_then(|v| v.live.get_mut(id))
            .filter(|n| {
                n.kind == kind
                    && n.token == token
                    && n.host.as_ref().is_none_or(|h| !h.has_exited())
            })
        else {
            return;
        };
        if session_id.is_empty() {
            return;
        }
        let address = match kind {
            AgentKind::Codex => Some(NativeAddress::Codex(session_id.to_owned())),
            AgentKind::Claude => inbox
                .filter(|path| path.is_absolute())
                .map(|path| NativeAddress::Claude(path.to_owned())),
        };
        if let Some(address) = address {
            node.delivery.register(address);
            node.registered = true;
        } else {
            node.delivery
                .unavailable("Claude did not publish a session inbox".into());
        }
        let provider = node.provider.clone();
        let mut dirty = false;
        if let Some(ws) = self.workspaces.iter_mut().find(|ws| ws.path == path) {
            if ws.nmk.session(id, kind) != Some(session_id) {
                ws.nmk.set_session(id, kind, session_id.to_owned());
                dirty = true;
            }
            // The session runs on the provider this generation was launched with; a later
            // resume uses it even if the configuration changed meanwhile.
            if ws.nmk.session_provider(id, kind) != Some(provider.as_str()) {
                ws.nmk.record_session_provider(id, kind, &provider);
                dirty = true;
            }
        }
        if dirty {
            self.mark_workspace_store_dirty();
        }
        // Held mail (the recovery summary, a first assignment) can go out now.
        self.nmk_schedule_flush(path, id);
    }
}
