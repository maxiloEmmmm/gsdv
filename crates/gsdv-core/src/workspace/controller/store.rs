use super::*;
/// Shared store operations for a workspace event loop.
impl WorkspaceController {
    /// 处理 workspace store writer 的 dirty 合并和后台保存。
    ///
    /// 触发条件：UI state owner 标记 workspace store dirty。
    /// 不能作为 AppEvent：持久化是业务副作用，不是 render state。
    /// 防止回归：高频 UI 变更在事件 drain 里同步写盘。
    pub fn process_workspace_store_writer(&mut self) {
        // A ledger read with finished work still in it owes a write nobody asked for.
        if self.workspace.workspace_store_dirty_at.is_none()
            && !self.workspace_store_save_pending
            && self
                .workspace
                .slots
                .iter()
                .any(|slot| slot.data.nmk_ledger.owes())
        {
            self.workspace.mark_workspace_store_dirty();
        }
        let Some(delay) = self.next_workspace_store_save_delay() else {
            return;
        };
        // 未到期或写入中：截止时间已在 `next_update_delay` 里，由前端事件循环唤醒。
        if !delay.is_zero() {
            crate::perf_log::count("app.schedule_timed_update.store_debounce");
            return;
        }
        if self.workspace_store_save_pending
            || self
                .workspace_store_writer
                .as_ref()
                .is_some_and(|task| !task.is_finished())
        {
            // 触发条件：保存期间又有业务状态被标记为 dirty。
            // 不能直接再开保存：短时间多次修改会把 writer 打爆。
            // 防止回归：大量 UI 状态变化导致同一 store 快照重复写盘。
            crate::perf_log::count("app.schedule_timed_update.store_in_flight");
            return;
        }
        self.workspace.workspace_store_dirty_at = None;
        self.start_workspace_store_save(Some(self.port.clone()));
    }
    /// Handle the background result in the app drain, e.g. ENOSPC -> retry and pause NMK's
    /// write commands until a save succeeds; Ok marks the ledgers it wrote as saved and lets them go of
    /// the finished work that is in files of its own now.
    pub fn workspace_store_saved(
        &mut self,
        result: Result<Vec<crate::nmk_ledger::DoneWritten>, String>,
    ) {
        self.workspace_store_save_pending = false;
        let saving = std::mem::take(&mut self.workspace_store_saving_ledgers);
        match result {
            Ok(done) => {
                for (path, rev) in saving {
                    if let Some(index) = self.workspace.slot_index_by_path(&path) {
                        self.workspace.slots[index].data.nmk_ledger.saved(rev);
                    }
                    // A closed workspace's write is done unless it changed again meanwhile.
                    if self
                        .pending_closed_ledgers
                        .get(&path)
                        .is_some_and(|write| write.rev == rev)
                    {
                        self.pending_closed_ledgers.remove(&path);
                    }
                }
                if self.workspace.workspace_store_dirty_at.is_none() {
                    self.workspace.nmk_defaults_dirty = false;
                }
                self.workspace_store_retry_at = None;
                if self.workspace.workspace_store_dirty_at.is_none() {
                    self.workspace.workspace_store_paused.send_replace(None);
                }
                for written in &done {
                    self.workspace.nmk_let_go_done(written);
                }
                // Tests start, and a K is answered, once their place in the queue is on disk.
                self.workspace.nmk_queues_follow();
            }
            Err(error) => {
                self.workspace.mark_workspace_store_dirty();
                self.workspace_store_retry_at = Some(Instant::now() + WORKSPACE_STORE_RETRY_DELAY);
                if self
                    .workspace
                    .workspace_store_paused
                    .send_replace(Some(error.clone()))
                    .is_none()
                {
                    self.push_toast(
                        format!("Save workspace: {error}. NMK paused."),
                        ToastLevel::Error,
                    );
                }
            }
        }
    }
    /// Spawn one snapshot write, e.g. a debounced edit or the final state at exit.
    pub fn start_workspace_store_save(&mut self, repaint: Option<FrontendPort>) {
        self.workspace_store_save_pending = repaint.is_some();
        let workspaces: Vec<WorkspaceViewData> = self
            .workspace
            .slots
            .iter()
            .map(|slot| slot.data.clone())
            .collect();
        let active_workspace = self.active_workspace();
        let rail_collapsed = self.rail_collapsed;
        let focus_filter_enabled = self.focus_filter_enabled;
        let spotlight_agents = self.spotlight_agents.clone();
        let spotlight_rank_mode = self.spotlight_rank_mode;
        // Which ledger revisions this snapshot writes (open workspaces, then closed ones).
        self.workspace_store_saving_ledgers = workspaces
            .iter()
            .filter_map(|workspace| {
                let write = workspace.nmk_ledger.unsaved()?;
                Some((workspace.path.clone(), write.rev))
            })
            .chain(
                self.pending_closed_ledgers
                    .iter()
                    .map(|(path, write)| (path.clone(), write.rev)),
            )
            .collect();
        let closed: Vec<crate::nmk_ledger::LedgerWrite> =
            self.pending_closed_ledgers.values().cloned().collect();
        let defaults = self
            .workspace
            .nmk_defaults_dirty
            .then(|| self.workspace.nmk_defaults.clone());
        let events = self.events.clone();

        self.workspace_store_writer = Some(crate::task::spawn_blocking_on(
            &self.workspace.background_runtime,
            move || {
                let saved = data::save_workspace_store_and_defaults(
                    &workspaces,
                    active_workspace,
                    rail_collapsed,
                    focus_filter_enabled,
                    &spotlight_agents,
                    spotlight_rank_mode,
                    &closed,
                    defaults.as_ref(),
                );
                if let Some(ctx) = repaint {
                    let result = saved.as_ref().map_err(ToString::to_string);
                    let _ = events.send(AppEvent::WorkspaceStoreSaved(result.cloned()));
                    ctx.request_repaint();
                }
                saved
            },
        ));
    }
    /// Finish older writes before saving any remaining dirty state, e.g. switch providers and
    /// quit; the NMK journals get their last row.
    pub fn flush_workspace_store_on_exit(&mut self) {
        self.flush_panel_store();
        for index in 0..self.workspace.slots.len() {
            self.workspace.nmk_let_go(index);
        }
        crate::file_sink::flush_on_exit(self.workspace.background_runtime.handle());
        let saved = self.finish_workspace_store_save();
        if self.workspace.workspace_store_dirty_at.take().is_some()
            || saved.is_err()
            || self.workspace.workspace_store_paused.borrow().is_some()
        {
            self.start_workspace_store_save(None);
            if let Err(error) = self.finish_workspace_store_save() {
                eprintln!("Save workspace on exit: {error}");
            }
        }
    }
    /// Wait only during shutdown so an older snapshot cannot finish after the final one.
    pub fn finish_workspace_store_save(&mut self) -> std::io::Result<()> {
        let Some(task) = self.workspace_store_writer.take() else {
            return Ok(());
        };
        self.workspace
            .background_runtime
            .block_on(task)
            .map_err(std::io::Error::other)?
            .map(drop)
    }
    /// Dispatches runtime settings persistence away from update.
    /// Dispatch the persistence the settings controls requested, in the event drain.
    ///
    /// Example: pomodoro disabled in Settings -> clock reset, overlay removed, settings saved.
    pub fn process_pending_settings_side_effects(&mut self) {
        if self.pending_runtime_settings_save {
            self.pending_runtime_settings_save = false;
            // 设置编辑已入队；禁用时在同一 drain 内复位时钟并移除旧的休息浮层。
            if !self.runtime_settings.pomodoro_enabled {
                self.pomodoro.start_working(Instant::now());
            }
            self.sync_pomodoro_overlay();
            self.spawn_runtime_settings_save(self.runtime_settings.clone());
        }
        if self.pending_language_settings_save {
            self.pending_language_settings_save = false;
            self.spawn_app_language_save(self.app_language);
        }
        if self.pending_network_settings_save {
            self.pending_network_settings_save = false;
            self.spawn_network_settings_save(self.workspace.network_settings.clone());
        }
        if self.pending_remote_server_restart {
            self.pending_remote_server_restart = false;
            self.restart_remote_server(true);
        }
        if self.pending_default_agent_kind_save {
            self.pending_default_agent_kind_save = false;
            self.spawn_default_agent_kind_save(self.default_agent_kind);
        }
    }
    pub fn spawn_runtime_settings_save(&self, settings: RuntimeSettings) {
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let _ =
                crate::task::spawn_blocking(move || data::save_runtime_settings(&settings)).await;
        });
    }
    /// 将语言设置持久化派发到后台，避免阻塞 UI 更新。
    pub fn spawn_app_language_save(&self, language: AppLanguage) {
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let _ = crate::task::spawn_blocking(move || data::save_app_language(language)).await;
        });
    }
    /// 将默认 agent 类型持久化派发到后台。
    pub fn spawn_default_agent_kind_save(&self, agent_kind: AgentKind) {
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let _ = crate::task::spawn_blocking(move || data::save_default_agent_kind(agent_kind))
                .await;
        });
    }
    /// Read Codex's own switches in the background, or write them first; one at a time, the answer is
    /// `AppEvent::CodexExtras`. Example: Settings opens -> None; "imagegen only" -> Some(ONLY_IMAGEGEN).
    pub fn start_codex_extras(&mut self, want: Option<crate::codex_extras::CodexExtras>) {
        use crate::codex_extras::{load, save};
        if std::mem::replace(&mut self.codex_extras_busy, true) {
            return;
        }
        let events = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || want.map_or_else(load, save))
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = events.send(AppEvent::CodexExtras(result));
        });
    }
    /// Dispatches network settings persistence away from update.
    pub fn spawn_network_settings_save(&self, settings: NetworkSettings) {
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let _ =
                crate::task::spawn_blocking(move || data::save_network_settings(&settings)).await;
        });
    }
}
