//! 输入命令 dispatch 和 route 切换 glue。
//!
//! 本模块把 input runtime 产出的 UI 命令路由到业务 owner；
//! 它只做轻量状态切换或派发后台任务。

use super::*;
use crate::workspace::hook;

impl GsdvGuiApp {
    /// Returns whether the center workspace surface may consume keyboard text.
    pub(super) fn center_surface_accepts_keyboard_input(&self) -> bool {
        self.top_input_layer().is_none() && !self.suppress_default_agent_input
    }

    /// 测试兼容入口，只解析传入的输入快照。
    #[cfg(test)]
    pub(super) fn read_base_route_command(&self, input: &egui::InputState) -> Option<UiCommand> {
        read_base_route_command_for_input(input, self.app_fullscreen)
    }

    /// Allows Helix toggling only where terminal-style shortcut capture is expected.
    pub(super) fn helix_shortcut_allowed(&self, text_input_focused: bool) -> bool {
        if let Some((_, layer)) = self.top_input_layer() {
            return matches!(layer, LayerKind::Terminal | LayerKind::Helix);
        }
        self.current_workspace().is_some_and(|workspace| {
            !text_input_focused
                || matches!(
                    workspace.center_mode,
                    CenterMode::Agent | CenterMode::Terminal
                )
        })
    }

    pub(super) fn dispatch_ui_command(&mut self, ctx: &egui::Context, command: UiCommand) {
        self.suppress_default_agent_input = true;
        match command {
            UiCommand::CloseTopLayer => self.close_top_keyboard_layer(),
            UiCommand::ToggleAppFullscreen => self.toggle_app_fullscreen(ctx),
            UiCommand::MoveAgentFocus(direction) => {
                self.move_agent_focus(self.active_workspace(), direction)
            }
            UiCommand::OpenHelp => self.set_active_app_dialog(Some(AppDialog::Help)),
            UiCommand::SaveDocument => {
                if matches!(
                    self.active_app_dialog(),
                    Some(AppDialog::WorkflowQuickModal)
                ) || self.workflow_task_surface_visible()
                {
                    self.save_active_workflow_step(ctx, None);
                } else {
                    self.save_active_document();
                }
            }
            UiCommand::CopyWorkflowPath => self.copy_selected_workflow_path(ctx),
            UiCommand::CaptureScreenshot => self.request_egui_screenshot(ctx, "hotkey"),
            UiCommand::ToggleWorkspaceTerminal => self.route_to_workspace_terminal_drawer(),
            UiCommand::ToggleNotifications => self.toggle_notifications(),
            UiCommand::ToggleRecentMarkdownOutline => self.toggle_recent_markdown_outline_dialog(),
            UiCommand::ToggleOutlineWorkflowTab => self.toggle_outline_workflow_tab(ctx),
            UiCommand::ToggleWorkflowQuickModal => self.toggle_workflow_quick_modal(ctx),
            UiCommand::SetOutlinePanelCollapsed(collapsed) => {
                self.set_outline_panel_collapsed(collapsed)
            }
            UiCommand::PasteRecentMarkdownDiffsToAgent => {
                self.paste_recent_markdown_diffs_to_agent(ctx);
            }
            UiCommand::ToggleExtraTools => self.toggle_extra_tools(ctx),
            UiCommand::ToggleRecentAgentHelixTargets => {
                self.toggle_recent_agent_helix_targets_dialog()
            }
            UiCommand::AgentMarkdownShortcut => self.route_agent_markdown_shortcut(),
            UiCommand::ToggleMarkdownEditorPreview => {
                self.suppress_editor_input = true;
                self.toggle_markdown_editor_preview();
            }
            UiCommand::SetCenterMode(mode) => self.set_center_mode(mode),
            UiCommand::ToggleHelix => {
                self.close_notifications_without_restore();
                self.toggle_helix_drawer(ctx);
            }
            UiCommand::AddWorkspace => self.add_workspace_from_dialog(ctx),
            UiCommand::OpenSettings => self.set_active_app_dialog(Some(AppDialog::Settings)),
            UiCommand::SwitchActiveWorkspace => self.switch_active_workspace_forward(),
            UiCommand::SwitchInactiveWorkspace => self.switch_inactive_workspace_forward(),
            UiCommand::SelectAgentSlot(slot_index) => self.select_agent_slot_by_index(slot_index),
        }
    }

    /// Toggles app chrome visibility for focused center work.
    pub(super) fn toggle_app_fullscreen(&mut self, ctx: &egui::Context) {
        self.app_fullscreen = !self.app_fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!self.app_fullscreen));
        self.request_app_repaint();
    }

    /// 更新本地 Outline 面板折叠状态，并安排 workspace store 保存。
    ///
    /// 适用场景：egui 按钮先投递 AppEvent，再由统一 drain 更新渲染状态。
    /// 例：`SetOutlinePanelCollapsed(true) -> 28px restore strip`。
    fn set_outline_panel_collapsed(&mut self, collapsed: bool) {
        let Some(workspace) = self.current_workspace_mut() else {
            return;
        };
        if workspace.outline_panel_collapsed == collapsed {
            return;
        }
        workspace.outline_panel_collapsed = collapsed;
        self.mark_workspace_store_dirty();
        self.request_app_repaint();
    }

    /// Esc belongs to the top interactive layer. Terminal drawers forward it to their child.
    /// Example: a toast above Help leaves Help as the Escape target.
    pub(super) fn keyboard_layer_can_close_with_escape(&self) -> bool {
        match self.top_input_layer() {
            Some((_, LayerKind::Terminal | LayerKind::Helix)) => false,
            Some(_) => true,
            None => false,
        }
    }

    pub(super) fn set_center_mode(&mut self, mode: CenterMode) {
        let Some(workspace) = self.current_workspace_mut() else {
            return;
        };
        let mode = match mode {
            CenterMode::Terminal => CenterMode::Agent,
            mode => mode,
        };
        self.set_workspace_mode(self.active_workspace(), mode);
        self.persist_workspaces();
    }

    pub(super) fn toggle_agent_markdown_center_mode(&mut self) {
        let Some(workspace) = self.current_workspace_mut() else {
            return;
        };
        let (center_mode, previous_center_mode) =
            agent_markdown_toggle_modes(workspace.center_mode, workspace.previous_center_mode);
        workspace.previous_center_mode = previous_center_mode;
        self.set_workspace_mode(self.active_workspace(), center_mode);
        self.persist_workspaces();
    }

    pub(super) fn close_top_keyboard_layer(&mut self) {
        if let Some((id, _)) = self.top_input_layer() {
            self.close_overlay(id);
        }
    }

    pub(super) fn close_input_overlays_for_navigation(&mut self) {
        self.close_notifications_without_restore();
        self.close_extra_tools();
        self.set_layer(LayerKind::Terminal, None);
        self.set_layer(LayerKind::Helix, None);
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
    }

    pub(super) fn route_to_agent(&mut self) {
        self.close_input_overlays_for_navigation();
        let Some(workspace) = self.current_workspace_mut() else {
            return;
        };
        workspace.previous_center_mode = CenterMode::Agent;
        self.replace_workspace_page(self.active_workspace(), CenterMode::Agent);
        self.persist_workspaces();
    }

    pub(super) fn route_agent_markdown_shortcut(&mut self) {
        let should_route_to_agent = self.layer(LayerKind::Notifications).is_some()
            || self.layer(LayerKind::ExtraTools).is_some()
            || self.workspace_terminal_drawer_is_open()
            || self.helix_drawer_is_open();
        if should_route_to_agent {
            self.route_to_agent();
        } else {
            self.toggle_agent_markdown_center_mode();
        }
    }

    pub(super) fn route_to_workspace_terminal_drawer(&mut self) {
        self.close_notifications_without_restore();
        self.close_extra_tools();
        self.toggle_workspace_terminal_drawer();
    }

    pub(super) fn toggle_workspace_terminal_drawer(&mut self) {
        if self.common.workspace.workspaces.is_empty() {
            return;
        }
        self.set_layer(LayerKind::Helix, None);
        let drawer = (!self.workspace_terminal_drawer_is_open()).then_some(AppLayer::Terminal);
        self.set_layer(LayerKind::Terminal, drawer);
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
    }

    pub(super) fn open_helix_drawer_for_active_workspace(&mut self) {
        // 终端已在自己的 Helix 主路由绘制 PTY；后台启动完成不应再打开桌面抽屉。
        if self.common.workspace.workspaces.is_empty() {
            return;
        }
        self.set_layer(LayerKind::Terminal, None);
        self.set_layer(LayerKind::Helix, Some(AppLayer::Helix));
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
    }

    /// 切换当前工作区的 Helix 抽屉，例如关闭的抽屉 -> 打开工作区根目录。
    pub(super) fn toggle_helix_drawer(&mut self, ctx: &egui::Context) {
        if self.helix_drawer_is_open() {
            self.set_layer(LayerKind::Helix, None);
            self.queue_app_event(AppEvent::Workspace(
                WorkspaceEvent::SyncTerminalEventRepaintFlags,
            ));
        } else if self.current_workspace().is_some() {
            self.open_workspace_helix_drawer(ctx);
        }
    }

    /// 切换最近 Agent Helix 目标弹窗。
    pub(super) fn toggle_recent_agent_helix_targets_dialog(&mut self) {
        if matches!(
            self.active_app_dialog(),
            Some(AppDialog::RecentAgentHelixTargets)
        ) {
            self.set_active_app_dialog(None);
            return;
        }
        self.set_active_app_dialog(Some(AppDialog::RecentAgentHelixTargets));
    }

    /// 从最近列表重新打开 Agent Helix 目标。
    pub(super) fn open_recent_agent_helix_target(
        &mut self,
        ctx: &egui::Context,
        target: RecentHelixTarget,
    ) {
        let spec = HelixLaunchSpec {
            workdir: target.workdir,
            file: target.file,
            line: target.line,
        };
        self.open_terminal_file_helix_drawer(ctx, spec);
    }
}

pub(super) use shared::commands::*;
