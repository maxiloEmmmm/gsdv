//! Store 与设置持久化副作用。
//!
//! 这里处理 dirty 合并和后台写盘。持久化不是渲染语义，不能通过
//! AppEvent drain 直接写盘，只能由业务 owner 标记 dirty 后异步合并保存。

use super::*;

impl GsdvGuiApp {
    /// 标记 workspace store 需要保存，由独立 writer 合并实际磁盘写入。
    ///
    /// 这里只记录 dirty 和唤醒时间，不做序列化，也不写磁盘。
    pub(super) fn mark_workspace_store_dirty(&mut self) {
        self.workspace_store_dirty_at
            .get_or_insert_with(Instant::now);
    }

    /// 处理 workspace store writer 的 dirty 合并和后台保存。
    ///
    /// 触发条件：UI state owner 标记 workspace store dirty。
    /// 不能作为 AppEvent：持久化是业务副作用，不是 render state。
    /// 防止回归：高频 UI 变更在事件 drain 里同步写盘。
    pub(super) fn process_workspace_store_writer(&mut self, ctx: &egui::Context) {
        let Some(delay) = self.next_workspace_store_save_delay() else {
            return;
        };
        if !delay.is_zero() {
            crate::gui::perf_log::count("app.schedule_timed_update.store_debounce");
            self.schedule_timed_update(ctx, delay);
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
            crate::gui::perf_log::count("app.schedule_timed_update.store_in_flight");
            self.schedule_timed_update(ctx, WORKSPACE_STORE_SAVE_DEBOUNCE);
            return;
        }
        self.workspace_store_dirty_at = None;
        self.start_workspace_store_save(Some(ctx.clone()));
    }

    /// Handle the background result in the app drain, e.g. ENOSPC -> retry and suspend new NMK work.
    pub(super) fn workspace_store_saved(&mut self, result: Result<(), String>) {
        self.workspace_store_save_pending = false;
        match result {
            Ok(()) => {
                self.workspace_store_retry_at = None;
                if self.workspace_store_dirty_at.is_none() {
                    self.nmk_finalize_saved_migrations();
                }
                if self.workspace_store_dirty_at.is_none()
                    && self.workspace_store_paused.send_replace(false)
                {
                    self.enter_nmk_workspace();
                }
            }
            Err(error) => {
                self.mark_workspace_store_dirty();
                self.workspace_store_retry_at = Some(Instant::now() + WORKSPACE_STORE_RETRY_DELAY);
                if !self.workspace_store_paused.send_replace(true) {
                    self.pause_nmk_for_store_failure(&error);
                    self.push_toast(
                        format!("Save workspace: {error}. NMK paused."),
                        theme::danger(),
                    );
                }
            }
        }
    }

    /// Spawn one snapshot write, e.g. a debounced edit or the final state at exit.
    fn start_workspace_store_save(&mut self, repaint: Option<egui::Context>) {
        self.workspace_store_save_pending = repaint.is_some();
        let workspaces = self.workspaces.clone();
        let active_workspace = self.active_workspace();
        let rail_collapsed = self.rail_collapsed;
        let focus_filter_enabled = self.focus_filter_enabled;
        let spotlight_agents = self.spotlight_agents.clone();
        let spotlight_rank_mode = self.spotlight_rank_mode;
        let closed = self.pending_closed_nmk.clone();
        let events = self.app_event_tx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.workspace_store_writer = Some(self.background_runtime.spawn_blocking(move || {
            let saved = data::save_workspace_store_with_nmk(
                &workspaces,
                active_workspace,
                rail_collapsed,
                focus_filter_enabled,
                &spotlight_agents,
                spotlight_rank_mode,
                &closed,
            );
            if let Some(ctx) = repaint {
                let result = saved.as_ref().map(|_| ()).map_err(ToString::to_string);
                let _ = events.send(AppEvent::WorkspaceStoreSaved(result));
                repaint_controller.request_repaint(&ctx);
            }
            saved
        }));
    }

    /// Finish older writes before saving any remaining dirty state, e.g. switch providers and quit.
    pub(super) fn flush_workspace_store_on_exit(&mut self) {
        let saved = self.finish_workspace_store_save();
        if self.workspace_store_dirty_at.take().is_some()
            || saved.is_err()
            || *self.workspace_store_paused.borrow()
        {
            self.start_workspace_store_save(None);
            if let Err(error) = self.finish_workspace_store_save() {
                eprintln!("Save workspace on exit: {error}");
            }
        }
    }

    /// Wait only during shutdown so an older snapshot cannot finish after the final one.
    fn finish_workspace_store_save(&mut self) -> std::io::Result<()> {
        let Some(task) = self.workspace_store_writer.take() else {
            return Ok(());
        };
        self.background_runtime
            .block_on(task)
            .map_err(std::io::Error::other)?
    }

    /// Dispatches theme persistence away from update.
    pub(super) fn spawn_theme_mode_save(&self, mode: theme::ThemeMode) {
        self.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || data::save_theme_mode(mode)).await;
        });
    }

    /// Dispatches runtime settings persistence away from update.
    pub(super) fn spawn_runtime_settings_save(&self, settings: RuntimeSettings) {
        self.background_runtime.spawn(async move {
            let _ =
                tokio::task::spawn_blocking(move || data::save_runtime_settings(&settings)).await;
        });
    }

    /// 将语言设置持久化派发到后台，避免阻塞 UI 更新。
    pub(super) fn spawn_app_language_save(&self, language: AppLanguage) {
        self.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || data::save_app_language(language)).await;
        });
    }

    /// 将默认 agent 类型持久化派发到后台。
    pub(super) fn spawn_default_agent_kind_save(&self, agent_kind: AgentKind) {
        self.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || data::save_default_agent_kind(agent_kind))
                .await;
        });
    }

    /// 将全局 outline 收藏保存派发到后台。
    pub(super) fn spawn_global_outline_favorites_save(&self, favorites: BTreeSet<PathBuf>) {
        self.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                data::save_global_outline_favorites(&favorites)
            })
            .await;
        });
    }

    /// 将 workspace outline 收藏保存派发到后台。
    pub(super) fn spawn_workspace_outline_favorites_save(
        &self,
        workspace_path: PathBuf,
        favorites: BTreeSet<PathBuf>,
    ) {
        self.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                data::save_workspace_outline_favorites(&workspace_path, &favorites)
            })
            .await;
        });
    }

    /// Dispatches font settings persistence away from update.
    pub(super) fn spawn_font_settings_save(&self, settings: FontSettings) {
        self.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || data::save_font_settings(&settings)).await;
        });
    }

    /// Dispatches network settings persistence away from update.
    pub(super) fn spawn_network_settings_save(&self, settings: NetworkSettings) {
        self.background_runtime.spawn(async move {
            let _ =
                tokio::task::spawn_blocking(move || data::save_network_settings(&settings)).await;
        });
    }
}
