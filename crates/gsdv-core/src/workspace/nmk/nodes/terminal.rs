//! Interactive terminal ownership for individual NMK nodes.
use super::*;
use crate::nmk_journal::NmkEvent;

/// Default time a launched node has to `nmk connect` before it is reported as not ready.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Reason shown for a node that never connected, e.g. on a K's block item and in its status.
pub(in crate::workspace::nmk) const NOT_READY: &str = "agent 未就绪：启动后一直没有连接 gsdv（nmk connect），可能停在交互对话框（例如目录信任、登录、更新提示）。打开它的终端处理后会自动继续";

/// Reason shown for a node whose process exited before it connected (O-30), followed by the
/// last line it printed and the exit status; opening it again starts a new attempt.
pub(in crate::workspace::nmk) const START_FAILED: &str = "agent 未就绪：启动失败";

/// Time a launched node has to connect, e.g. `GSDV_NMK_CONNECT_TIMEOUT_SECS=3` in E2E -> 3 s.
fn connect_timeout() -> std::time::Duration {
    std::env::var("GSDV_NMK_CONNECT_TIMEOUT_SECS")
        .ok()
        .and_then(|secs| secs.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map(std::time::Duration::from_secs)
        .unwrap_or(CONNECT_TIMEOUT)
}

/// Status of a K whose last turn ended without any protocol command while it still holds an
/// undelivered assignment (O-29); both frontends show it on the K's card.
pub const UNDELIVERED: &str = "空闲 · 未交付";

/// Status of a K waiting for a free worktree (O-47) with `ahead` Ks before it in the queue;
/// both frontends and the overview show it. Example: 1 -> "等 worktree：前面 1 个".
pub fn worktree_wait_status(ahead: usize) -> String {
    format!("等 worktree：前面 {ahead} 个")
}

/// Status of a held K that gave its worktree up while it waits (O-47), `wait` being what its
/// hold waits for in words; both frontends show it. Example: "等 d20" -> "已让出 worktree · 等 d20".
pub fn worktree_yielded_status(wait: &str) -> String {
    format!("已让出 worktree · {wait}")
}

impl WorkspaceRuntime {
    /// The assignment an idle K left undelivered after a quiet turn (O-29), while it is still
    /// that K's active assignment and does not wait on the ledger (O-42: a later `block` or
    /// `depend` makes the mark moot), e.g. k2 after a turn without `result` -> Some("c7").
    pub fn nmk_undelivered(&self, path: &Path, id: &str) -> Option<&str> {
        let ws = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .find(|w| w.path == path)?;
        let live = self.nmk_view(path)?.live.get(id)?;
        let change = live.undelivered.as_deref().filter(|_| !live.busy)?;
        let waits = ws
            .nmk
            .changes
            .get(change)
            .is_none_or(|record| record.worker_waits(id));
        (ws.nmk.active_assignment(id) == Some(change) && !waits).then_some(change)
    }

    /// How many Ks are ahead of a K waiting for a free worktree (`GSDV_NMK_MAX_WORKTREES`,
    /// O-47), e.g. k3 second in the queue -> Some(1); None when it is not queued.
    pub fn nmk_worktree_wait(&self, path: &Path, id: &str) -> Option<usize> {
        self.nmk_view(path)?
            .worktree_queue
            .iter()
            .position(|queued| queued == id)
    }

    /// The runtime facts of the progress board: every running node with whether it is in a
    /// turn, and the Ks queued for a worktree. Example: k3 in a turn, k14 idle, k7 queued ->
    /// {running: {k3: true, k14: false}, queued: {k7}}; a closed workspace -> empty.
    pub fn nmk_live(&self, path: &Path) -> crate::nmk_board::Live {
        let Some(view) = self.nmk_view(path) else {
            return crate::nmk_board::Live::default();
        };
        crate::nmk_board::Live {
            running: view
                .live
                .iter()
                .filter(|(_, node)| node.host.as_ref().is_none_or(|host| !host.has_exited()))
                .map(|(id, node)| (id.clone(), node.busy))
                .collect(),
            queued: view.worktree_queue.iter().cloned().collect(),
        }
    }

    /// What a K waits for, for its card: its place in the queue for a worktree slot, that it
    /// gave its tree up while held (O-47), or what its hold names while it keeps its tree
    /// (O-53), each waited change with its name and who is on it (the board's words); None
    /// otherwise. Example: k3 second in the queue -> "等 worktree：前面 1 个"; k1 held by `depend
    /// c20` without a tree -> "已让出 worktree · 等 导出 c20（k4 正在做）"; k2 after `depend d24`
    /// with its tree -> "等 d24".
    pub fn nmk_wait_status(&self, path: &Path, id: &str) -> Option<String> {
        if let Some(ahead) = self.nmk_worktree_wait(path, id) {
            return Some(worktree_wait_status(ahead));
        }
        let view = self.nmk_view(path)?;
        let state = &self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .find(|w| w.path == path)?
            .nmk;
        if !state.workers.contains_key(id) || view.worktree_pending.contains(id) {
            return None;
        }
        let holds = crate::nmk_scheduler::worker_holds(state, id)?;
        // What the hold still waits for, with names and who is on each waited change.
        let wait = holds
            .iter()
            .find(|block| !block.waits_for.is_empty())
            .map(|block| {
                crate::nmk_board::wait_text(
                    state,
                    &view.requirements,
                    &self.nmk_live(path),
                    &block.left(state),
                    crate::data::AppLanguage::Chinese,
                )
            });
        if !state.worktrees.contains_key(id) {
            let subject = wait.unwrap_or_else(|| {
                holds
                    .first()
                    .map(|block| block.reason_line(state))
                    .unwrap_or_default()
            });
            return Some(worktree_yielded_status(&subject));
        }
        // Still on its tree: a hold that waits for changes or decisions is not in the change's
        // N inbox, so the card says what is left.
        wait
    }

    /// Return the runtime busy flag for a graph node, e.g. unopened K -> false.
    pub fn nmk_node_busy(&self, path: &Path, id: &str) -> bool {
        self.nmk_view(path)
            .and_then(|view| view.live.get(id))
            .is_some_and(|node| node.busy)
    }

    /// A launched node that never connected (connect check), e.g. k1 at a trust prompt -> true.
    pub fn nmk_node_stalled(&self, path: &Path, id: &str) -> bool {
        self.nmk_view(path)
            .and_then(|view| view.live.get(id))
            .is_some_and(|node| node.stalled)
    }

    /// The provider-failure status of a node while gsdv re-delivers after a backoff, e.g. k4
    /// -> Some("provider 繁忙，30 秒后重试（第 1 次）：…429…"); None when its last turn was fine.
    pub fn nmk_provider_retry(&self, path: &Path, id: &str) -> Option<&str> {
        let view = self.nmk_view(path)?;
        view.mailboxes
            .get(id)
            .filter(|mailbox| mailbox.provider_failures > 0)?;
        view.statuses.get(id).map(String::as_str)
    }

    /// The warning a node shows: a provider retry, or why it is not ready (it never connected,
    /// or its process exited before connecting, O-30). Example: the 6r6z1y N whose Codex quit
    /// with "account/read failed" -> Some("agent 未就绪：启动失败…：account/read failed: …").
    pub fn nmk_node_attention(&self, path: &Path, id: &str) -> Option<&str> {
        self.nmk_provider_retry(path, id).or_else(|| {
            self.nmk_node_stalled(path, id)
                .then(|| self.nmk_terminal_status(path, id))
                .flatten()
        })
    }

    /// Check if the active NMK view needs animation frames, e.g. an unopened pane has no running turn.
    pub fn nmk_has_busy_node(&self, index: usize) -> bool {
        self.slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|workspace| self.nmk_view(&workspace.path))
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
            .nmk_view(path)
            .and_then(|view| view.live.get(id))
            .is_some_and(|node| node.kind == AgentKind::Claude)
        {
            self.nmk_set_busy(path, id, busy);
        }
    }

    /// Get the same node grid used by both frontends. Example: K1 -> M -> K1 retains its output.
    pub fn nmk_host(&self, path: &Path, id: &str) -> Option<&WorkspaceTerminalHost> {
        self.nmk_view(path)?.live.get(id)?.host.as_ref()
    }

    /// The node's live process generation, so a reader can tell a restarted process from the old
    /// one. Example: k1 relaunched -> a new number; k1 never started -> None.
    pub fn nmk_generation(&self, path: &Path, id: &str) -> Option<u128> {
        Some(self.nmk_view(path)?.live.get(id)?.generation)
    }

    /// Get a node's interactive terminal. Example: the UI resizes a selected K's grid.
    pub fn nmk_host_mut(&mut self, path: &Path, id: &str) -> Option<&mut WorkspaceTerminalHost> {
        self.nmk_view_mut(path)?.live.get_mut(id)?.host.as_mut()
    }

    /// Inspect a launch failure or exit status. Example: provider executable missing.
    pub fn nmk_terminal_status(&self, path: &Path, id: &str) -> Option<&str> {
        self.nmk_view(path)?.statuses.get(id).map(String::as_str)
    }

    /// A node counts as running while the OS is opening its PTY. Example: disable a duplicate Start.
    pub fn nmk_host_running(&self, index: usize, id: &str) -> bool {
        self.slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|w| self.nmk_view(&w.path))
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
        let index = self.slot_index_by_path(path)?;
        let slot = &mut self.slots[index];
        let node = slot
            .nmk
            .as_mut()?
            .live
            .get_mut(id)
            .filter(|node| node.generation == generation)?;
        let ws = &mut slot.data;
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
        if provider != configured
            && !(configured.is_empty() && provider == crate::data::CODEX_MODEL_PROVIDER_OPENAI)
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
        self.stop_nmk_node_because(index, id, None);
    }

    /// [`Self::stop_nmk_node`] with the reason its `stop` row records, when there is one.
    /// Example: (m2, Some("no open change")) -> `stop {agent: m2, reason: "no open change"}`.
    pub(in crate::workspace::nmk) fn stop_nmk_node_because(
        &mut self,
        index: usize,
        id: &str,
        reason: Option<&str>,
    ) {
        if let Some(slot) = self.slots.get_mut(index)
            && let Some(view) = slot.nmk.as_mut()
        {
            // A step's submit permission is the ledger's (O-46): an internal stop (restart,
            // provider switch, worktree release) keeps it; only the user's Stop revokes it.
            view.idle_since.remove(id);
            if view.live.remove(id).is_some() {
                let path = &slot.data.path;
                let mut row = serde_json::json!({"agent": id});
                if let Some(reason) = reason {
                    row["reason"] = serde_json::json!(reason);
                }
                crate::nmk_journal::record(path, NmkEvent::Stop, row);
            }
            view.statuses.insert(id.to_owned(), "Stopped".into());
        }
        // A stopped N no longer prepares; another may start.
        if NmkRole::of(id) == Some(NmkRole::N) {
            self.nmk_prepare_soon(index);
        }
    }

    /// Stop a live node because its settings changed: the NMK settings save (O-63) and a
    /// node's own Set model / provider / CLI (O-70) take this one path. The stop is journaled
    /// with its reason and whether a turn was running; a turn it cuts off is handled like an
    /// interrupted one: that turn's batch goes back to the front of the mailbox after a note,
    /// and the restarted process gets them. A node not live is stopped plainly.
    /// Example: k2 busy on its release note when the user sets its model -> `stop {reason:
    /// "settings", scope: "node", busy: true}`, after the restart k2 reads 「上一轮因这个节点的设置
    /// 变更被结束…」 and the release note again.
    pub(in crate::workspace::nmk) fn stop_nmk_node_for_settings(
        &mut self,
        index: usize,
        id: &str,
        change: super::SettingsChange,
    ) {
        if !self.nmk_host_running(index, id) {
            self.stop_nmk_node(index, id);
            return;
        }
        let Some(slot) = self.slots.get_mut(index) else {
            return;
        };
        let Some(view) = slot.nmk.as_mut() else {
            return;
        };
        let busy = view.live.get(id).is_some_and(|node| node.busy);
        crate::nmk_journal::record(
            &slot.data.path,
            NmkEvent::Stop,
            serde_json::json!({"agent": id, "reason": crate::nmk_journal::STOP_SETTINGS,
                "scope": change.as_str(), "busy": busy}),
        );
        let mailbox = view.mailboxes.entry(id.to_owned()).or_default();
        // Only a turn still running is cut off; an ended one already consumed its batch.
        if busy {
            let note = crate::nmk_mailbox::MailEntry::recovery(change.note().to_owned());
            mailbox.requeue_in_flight(Some(note), |_| false);
        } else {
            mailbox.unconfirmed.clear();
        }
        view.idle_since.remove(id);
        view.live.remove(id);
        view.statuses.insert(id.to_owned(), "Stopped".into());
    }

    /// Accept an asynchronous launch only if its node generation is still live. Example: close workspace while starting.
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
                host.set_event_repaint_enabled(view.selected.as_deref() == Some(id));
                live.host = Some(host);
                view.statuses.remove(id);
                // One check, not polling: a node that has not connected by then is reported.
                let tx = self.app_event_tx.clone();
                let (check_path, check_id) = (path.to_owned(), id.to_owned());
                crate::task::spawn_on(&self.background_runtime, async move {
                    tokio::time::sleep(connect_timeout()).await;
                    (tx)(RuntimeEvent::ConnectCheck(check_path, check_id, generation));
                });
                self.nmk_terminal_changed(path, id, generation);
            }
            Err(error) => {
                view.live.remove(id);
                view.idle_since.remove(id);
                view.statuses.insert(id.to_owned(), error.clone());
                self.pause_nmk_for_delivery_failure(path, id, &error);
                self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
                // Like an N that exited by itself: not started to prepare again until the
                // user opens it.
                if let Some(index) = self.slot_index_by_path(path) {
                    self.nmk_start_failed(index, id, &error);
                }
            }
        }
    }

    /// The connect check of one generation: a live node that has not registered its session is
    /// marked not ready, journaled and toasted; a K with an active change gets a `Ready` block
    /// item on it, so its N and the canvas show why the work does not move.
    /// Example: k1 stuck at Codex's trust prompt for 60 s -> "c1 k1 未就绪：…" in the N's list.
    pub(in crate::workspace::nmk) fn nmk_connect_check(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
    ) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let Some(node) = view.live.get_mut(id).filter(|node| {
            node.generation == generation
                && !node.registered
                && node.host.as_ref().is_some_and(|host| !host.has_exited())
        }) else {
            return;
        };
        node.stalled = true;
        // Likely held by a dialog before `nmk connect`: the user's input has to reach it.
        node.release_input();
        view.statuses.insert(id.to_owned(), NOT_READY.to_owned());
        crate::nmk_journal::record(
            path,
            NmkEvent::NotReady,
            serde_json::json!({"agent": id, "after_secs": connect_timeout().as_secs()}),
        );
        self.push_toast(format!("{id}: {NOT_READY}"), ToastLevel::Warning);
        // A stalled N does not count as preparing: another may start.
        if NmkRole::of(id) == Some(NmkRole::N) {
            self.nmk_prepare_soon(index);
        }
        if NmkRole::of(id) == Some(NmkRole::K)
            && let Some(change) = self.slots[index]
                .data
                .nmk
                .active_assignment(id)
                .map(str::to_owned)
        {
            let action = crate::nmk_block::BlockedAction::Ready {
                agent: id.to_owned(),
            };
            self.nmk_hold(index, &change, action, NOT_READY);
        }
        self.mark_nmk_topology_dirty(index);
    }

    /// A node connected: drop its not-ready status (when it was reported) and any `Ready`
    /// block item left for it, also one persisted before a gsdv restart.
    /// Example: the user answered k1's trust prompt -> "c1 k1 未就绪" disappears.
    fn nmk_connected(&mut self, index: usize, id: &str, stalled: bool) {
        let path = self.slots[index].data.path.clone();
        if stalled && let Some(view) = self.nmk_view_mut(&path) {
            view.statuses.remove(id);
            self.mark_nmk_topology_dirty(index);
        }
        let action = crate::nmk_block::BlockedAction::Ready {
            agent: id.to_owned(),
        };
        let held: Vec<String> = self.slots[index]
            .data
            .nmk
            .changes
            .iter()
            .filter(|(_, change)| crate::nmk_block::Blocks::held(&change.blocks, &action).is_some())
            .map(|(change, _)| change.clone())
            .collect();
        for change in held {
            self.nmk_unhold(index, &change, &action);
        }
    }

    /// Retain final output and exit status until the next start. Example: Claude exits with code 1.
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
        // A Codex run began since the last read, also when it is already over by now (a
        // provider failure turn can begin and end between two reads).
        let mut begun = false;
        if let Some(host) = node.host.as_mut() {
            if node.kind == AgentKind::Codex {
                let (starts, running) = host.codex_nmk_turns();
                begun = starts > node.runs_seen;
                node.runs_seen = starts;
                busy = Some(running);
            }
        }
        let mut failed_start = None;
        let exited = node.host.as_ref().is_some_and(|h| h.has_exited());
        if let Some(status) = node.host.as_ref().and_then(|h| h.exited_status_label()) {
            busy = Some(false);
            // Exit can precede SessionStart, for example when directory trust is declined.
            // Release pending peer deliveries so the failure is visible to the operator.
            node.delivery.unavailable(format!("Agent exited: {status}"));
            // Exited before it ever connected: the start failed (O-30), e.g. Codex printed
            // "account/read failed: …" and quit. Shown as not ready, with its last line.
            let reported = view
                .statuses
                .get(id)
                .is_some_and(|shown| shown.starts_with(START_FAILED));
            if node.registered {
                view.statuses.insert(id.to_owned(), status);
            } else if !reported {
                node.stalled = true;
                let last = node
                    .host
                    .as_ref()
                    .and_then(WorkspaceTerminalHost::last_output_line)
                    .unwrap_or_default();
                let shown = format!(
                    "{START_FAILED}：{last}（{status}，连接 gsdv 之前退出；再次打开会重新启动）"
                );
                failed_start = Some((status, last));
                view.statuses.insert(id.to_owned(), shown);
            }
        }
        if let Some((status, last)) = failed_start
            && let Some(index) = self.slot_index_by_path(path)
        {
            crate::nmk_journal::record(
                path,
                NmkEvent::NotReady,
                serde_json::json!({"agent": id, "exited": status, "output": last}),
            );
            self.push_toast(format!("{id}: {START_FAILED}：{last}"), ToastLevel::Warning);
            self.mark_nmk_topology_dirty(index);
        }
        // An idle node whose run began since the last read starts its turn even when the
        // title already says Ready, so that turn still ends below (its rollout is read). Runs
        // that began and ended between two reads make one turn, judged by its last end.
        if begun
            && self
                .nmk_view(path)
                .and_then(|view| view.live.get(id))
                .is_some_and(|node| !node.busy)
        {
            self.nmk_set_busy(path, id, true);
        }
        if let Some(busy) = busy {
            self.nmk_set_busy(path, id, busy);
        }
        // After the turn edges: held input goes out once the CLI reads keys (the PTY probe's
        // event), and a Codex submit once its startup turn has ended (a title edge).
        if let Some(node) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|node| node.generation == generation)
        {
            node.release_input();
        }
        // An exited N no longer prepares; another may start.
        if exited
            && NmkRole::of(id) == Some(NmkRole::N)
            && let Some(index) = self.slot_index_by_path(path)
        {
            self.nmk_prepare_soon(index);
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
        let Some(view) = self.nmk_view_mut(path) else {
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
            .nmk_view_mut(path)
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
        let stalled = std::mem::take(&mut node.stalled);
        if let Some(address) = address {
            node.delivery.register(address);
            node.registered = true;
        } else {
            node.delivery
                .unavailable("Claude did not publish a session inbox".into());
        }
        // The Web session stream reads the conversation from this session's file.
        if let Some(host) = node.host.as_mut() {
            host.bind_session(kind, Some(session_id));
        }
        let provider = node.provider.clone();
        let mut dirty = false;
        if let Some(ws) = self
            .slots
            .iter_mut()
            .map(|slot| &mut slot.data)
            .find(|ws| ws.path == path)
        {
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
        if let Some(index) = self.slot_index_by_path(path) {
            self.nmk_connected(index, id, stalled);
        }
        // Held mail (the recovery summary, a first assignment) can go out now.
        self.nmk_schedule_flush(path, id);
    }
}
