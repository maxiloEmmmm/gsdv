//! Agent、主题切换和 terminal-backed session 重启业务。
//!
//! 本模块管理 agent slot 会话、主题切换后的重启，以及代理设置变化后的
//! 已打开终端重启。

use super::*;

impl GsdvGuiApp {
    /// Returns the opposite app theme for the top-level theme toggle.
    pub(super) fn next_theme_mode(&self) -> theme::ThemeMode {
        match self.common.workspace.theme_mode {
            theme::ThemeMode::Light => theme::ThemeMode::Dark,
            theme::ThemeMode::Dark => theme::ThemeMode::Light,
        }
    }

    /// Starts a theme switch, asking first when the active agent is running.
    pub(super) fn request_theme_switch(&mut self, ctx: &egui::Context) {
        let next_mode = self.next_theme_mode();
        if self.active_agent_host_is_running() {
            self.set_active_app_dialog(Some(AppDialog::ConfirmThemeSwitch { next_mode }));
        } else {
            self.apply_theme_switch(ctx, next_mode);
        }
    }

    /// Returns whether the selected workspace agent slot currently has a host.
    pub(super) fn active_agent_host_is_running(&self) -> bool {
        let slot = self.active_agent_slot();
        self.common
            .terminal_hosts
            .get(self.active_workspace())
            .and_then(|hosts| hosts.agents.get(&slot))
            .is_some_and(|slot| slot.host.is_some())
    }

    /// 立即停止 Agent 进程，同时保留 tab、配置和 session id。
    ///
    /// 适用场景：用户点击 tab 右键菜单。示例：running -> stopped panel。
    pub(super) fn stop_agent_slot(&mut self, index: usize, slot: AgentSlotId) {
        if !self.agent_slot_exists(index, &slot) {
            return;
        }
        self.mark_agent_slot_idle_after_terminal_exit(index, &slot);
        if let Some(hosts) = self.common.terminal_hosts.get_mut(index) {
            let host_slot = hosts.agents.entry(slot.clone()).or_default();
            host_slot.manually_stopped = true;
            host_slot.error = None;
            if let Some(mut host) = host_slot.host.take() {
                host.stop_process();
            }
        }
        self.sync_spotlight_slot_stop_order(index, &slot);
        if let Some(states) = self.common.agent_busy_watchdogs.get_mut(index) {
            states.remove(&slot);
        }
        self.request_app_repaint();
    }

    /// Applies the theme immediately and schedules persistence.
    pub(super) fn apply_theme_switch(&mut self, ctx: &egui::Context, mode: theme::ThemeMode) {
        self.common.workspace.theme_mode = mode;
        theme::set_mode(ctx, mode);
        // g6 图的颜色在解析时按主题定：重新解析打开的文档（mermaid 只在绘制时换色，复用布局缓存）。
        self.pending_markdown_reparse
            .extend(0..self.common.documents.len());
        self.spawn_theme_mode_save(mode);
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
        self.request_app_repaint();
    }

    /// Restarts the selected agent after a theme change requires a terminal reload.
    pub(super) fn restart_active_agent_after_theme_switch(&mut self, _ctx: &egui::Context) {
        let index = self.active_workspace();
        let Some(hosts) = self.common.terminal_hosts.get_mut(index) else {
            return;
        };
        let slot = self
            .common
            .active_agent_slots
            .get(index)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        let Some(agent) = hosts
            .agents
            .get_mut(&slot)
            .and_then(|slot| slot.host.as_mut())
        else {
            return;
        };
        agent.request_graceful_exit();
        if index >= self.common.pending_agent_theme_restarts.len() {
            self.common
                .pending_agent_theme_restarts
                .resize_with(index + 1, || None);
        }
        self.common.pending_agent_theme_restarts[index] =
            Some(Instant::now() + AGENT_THEME_RESTART_DELAY);
        self.push_toast(
            i18n::text(
                self.common.app_language,
                "Agent will restart to apply the theme",
            ),
            theme::warning(),
        );
    }

    /// Restarts the active agent slot and forces it to create a new session.
    pub(super) fn restart_active_agent_without_resume(&mut self, ctx: &egui::Context) {
        self.restart_agent(ctx, self.active_workspace(), false);
    }

    /// Restarts the selected workspace agent, optionally keeping its session id.
    pub(super) fn restart_agent(&mut self, ctx: &egui::Context, index: usize, resume: bool) {
        let slot = self
            .common
            .active_agent_slots
            .get(index)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        self.restart_agent_slot(ctx, index, slot, resume);
    }

    /// Switches agent kind and starts a fresh session for that workspace.
    pub(super) fn switch_agent_kind(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        next_kind: AgentKind,
    ) {
        let slot = self
            .common
            .active_agent_slots
            .get(index)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        self.switch_agent_slot_kind(ctx, index, slot, next_kind);
    }
}

pub(super) use shared::agent::*;
