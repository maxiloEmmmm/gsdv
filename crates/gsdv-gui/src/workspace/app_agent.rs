//! Agent、主题切换和 terminal-backed session 重启业务。
//!
//! 本模块管理 agent slot 会话、主题切换后的重启，以及代理设置变化后的
//! 已打开终端重启。

use super::*;

impl GsdvGuiApp {
    /// Returns the opposite app theme for the top-level theme toggle.
    pub(super) fn next_theme_mode(&self) -> theme::ThemeMode {
        match self.ctl.workspace.theme_mode {
            theme::ThemeMode::Light => theme::ThemeMode::Dark,
            theme::ThemeMode::Dark => theme::ThemeMode::Light,
        }
    }

    /// Starts a theme switch, asking first when the active agent is running.
    pub(super) fn request_theme_switch(&mut self, ctx: &egui::Context) {
        let next_mode = self.next_theme_mode();
        if self.active_agent_host_is_running() {
            self.ctl
                .set_active_app_dialog(Some(AppDialog::ConfirmThemeSwitch { next_mode }));
        } else {
            self.apply_theme_switch(ctx, next_mode);
        }
    }

    /// Returns whether the selected workspace agent slot currently has a host.
    pub(super) fn active_agent_host_is_running(&self) -> bool {
        let slot = self.ctl.active_agent_slot();
        self.ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.terminals)
            .and_then(|hosts| hosts.agents.get(&slot))
            .is_some_and(|slot| slot.host.is_some())
    }

    /// Applies the theme immediately and schedules persistence.
    pub(super) fn apply_theme_switch(&mut self, ctx: &egui::Context, mode: theme::ThemeMode) {
        self.ctl.workspace.theme_mode = mode;
        theme::set_mode(ctx, mode);
        // g6 图的颜色在解析时按主题定：重新解析打开的文档（mermaid 只在绘制时换色，复用布局缓存）。
        self.pending_markdown_reparse
            .extend(self.ctl.workspace.slots.iter().map(|slot| slot.id));
        self.spawn_theme_mode_save(mode);
        self.queue_frontend_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
        self.ctl.request_app_repaint();
    }

    /// Restarts the selected agent after a theme change requires a terminal reload.
    pub(super) fn restart_active_agent_after_theme_switch(&mut self, _ctx: &egui::Context) {
        let index = self.ctl.active_workspace();
        let Some(workspace_slot) = self.ctl.workspace.slots.get_mut(index) else {
            return;
        };
        let slot = workspace_slot.agent_slot.clone();
        let Some(agent) = workspace_slot
            .terminals
            .agents
            .get_mut(&slot)
            .and_then(|slot| slot.host.as_mut())
        else {
            return;
        };
        agent.request_graceful_exit();
        self.ctl.workspace.slots[index].theme_restart_at =
            Some(Instant::now() + AGENT_THEME_RESTART_DELAY);
        self.ctl.push_toast(
            i18n::text(
                self.ctl.app_language,
                "Agent will restart to apply the theme",
            ),
            ToastLevel::Warning,
        );
    }

    /// Restarts the active agent slot and forces it to create a new session.
    pub(super) fn restart_active_agent_without_resume(&mut self, ctx: &egui::Context) {
        self.restart_agent(ctx, self.ctl.active_workspace(), false);
    }

    /// Restarts the selected workspace agent, optionally keeping its session id.
    pub(super) fn restart_agent(&mut self, ctx: &egui::Context, index: usize, resume: bool) {
        let slot = self
            .ctl
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.agent_slot)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        self.ctl.restart_agent_slot(index, slot, resume);
    }
}

pub(super) use shared::agent::*;
