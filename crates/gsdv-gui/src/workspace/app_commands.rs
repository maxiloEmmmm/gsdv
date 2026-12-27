//! 输入命令 dispatch 和 route 切换 glue。
//!
//! 本模块把 input runtime 产出的 UI 命令路由到业务 owner；
//! 它只做轻量状态切换或派发后台任务。

use super::*;

impl GsdvGuiApp {
    /// Returns whether the center workspace surface may consume this frame's keyboard input.
    ///
    /// Ownership is the layer on top when the input was snapshotted, not after the drain:
    /// Example: Escape closes Help during the drain -> false for that frame, so no `^[`.
    pub(super) fn center_surface_accepts_keyboard_input(&self) -> bool {
        self.frame_input_layer.is_none() && !self.suppress_default_agent_input
    }

    pub(super) fn dispatch_ui_command(&mut self, ctx: &egui::Context, command: UiCommand) {
        self.suppress_default_agent_input = true;
        match command {
            UiCommand::CloseTopLayer => self.close_top_keyboard_layer(),
            UiCommand::ToggleAppFullscreen => self.toggle_app_fullscreen(ctx),
            UiCommand::MoveAgentFocus(direction) => {
                self.move_agent_focus(self.ctl.active_workspace(), direction)
            }
            UiCommand::SwitchView => self.switch_workspace_view(),
            UiCommand::Back => self.leave_center(),
            UiCommand::OpenHelp => self.ctl.set_active_app_dialog(Some(AppDialog::Help)),
            UiCommand::SaveDocument => {
                if self.nmk_doc_editing() {
                    self.nmk_save_doc();
                } else if matches!(
                    self.active_app_dialog(),
                    Some(AppDialog::WorkflowQuickModal)
                ) || self.workflow_task_surface_visible()
                {
                    self.ctl.save_active_workflow_step(None);
                } else {
                    self.ctl.save_active_document();
                }
            }
            UiCommand::CopyWorkflowPath => self.copy_selected_workflow_path(ctx),
            UiCommand::CaptureScreenshot => self.request_egui_screenshot(ctx, "hotkey"),
            UiCommand::ToggleWorkspaceTerminal => self.route_to_workspace_terminal_drawer(),
            UiCommand::ToggleNotifications => self.toggle_notifications(),
            UiCommand::ToggleRecentMarkdownOutline => self.toggle_recent_markdown_outline_dialog(),
            UiCommand::ToggleOutlineWorkflowTab => self.toggle_outline_workflow_tab(),
            UiCommand::ToggleWorkflowQuickModal => self.toggle_workflow_quick_modal(),
            UiCommand::SetOutlinePanelCollapsed(collapsed) => {
                self.set_outline_panel_collapsed(collapsed)
            }
            UiCommand::PasteRecentMarkdownDiffsToAgent => {
                self.paste_recent_markdown_diffs_to_agent();
            }
            UiCommand::ToggleExtraTools => self.toggle_extra_tools(),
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
                self.ctl.close_notifications_without_restore();
                self.toggle_helix_drawer();
            }
            UiCommand::AddWorkspace => self.add_workspace_from_dialog(),
            UiCommand::OpenSettings => self.ctl.set_active_app_dialog(Some(AppDialog::Settings)),
            UiCommand::SwitchActiveWorkspace => self.switch_active_workspace_forward(),
            UiCommand::SwitchInactiveWorkspace => self.switch_inactive_workspace_forward(),
            UiCommand::SelectAgentSlot(slot_index) => self.select_agent_slot_by_index(slot_index),
        }
    }

    /// Show the other view of the active workspace. Example: F1 or the switch in the rail in Agents ->
    /// N:M:K; again -> Agents with the page it was on.
    pub(super) fn switch_workspace_view(&self) {
        if let Some(workspace) = self.ctl.current_workspace() {
            let mode = workspace.nmk_settings.mode.toggled();
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Mode(workspace.path.clone(), mode),
            )));
        }
    }

    /// Close what the center shows over the view, as F7 does in the terminal. Example: the N:M:K
    /// view with n1 open -> the view alone; a document in the Agents view -> the agent.
    fn leave_center(&mut self) {
        if self.ctl.nmk_view_visible() {
            self.nmk_hit(super::app_nmk_side::Hit::CloseCenter);
        } else if self.ctl.router.current().center_mode() != CenterMode::Agent {
            self.set_center_mode(CenterMode::Agent);
        }
    }

    /// Toggles app chrome visibility for focused center work.
    pub(super) fn toggle_app_fullscreen(&mut self, ctx: &egui::Context) {
        self.app_fullscreen = !self.app_fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!self.app_fullscreen));
        self.ctl.request_app_repaint();
    }

    /// 更新本地 Outline 面板折叠状态，并安排 workspace store 保存。
    ///
    /// 适用场景：egui 按钮先投递 AppEvent，再由统一 drain 更新渲染状态。
    /// 例：`SetOutlinePanelCollapsed(true) -> 28px restore strip`。
    fn set_outline_panel_collapsed(&mut self, collapsed: bool) {
        let Some(workspace) = self.ctl.current_workspace_mut() else {
            return;
        };
        if workspace.outline_panel_collapsed == collapsed {
            return;
        }
        workspace.outline_panel_collapsed = collapsed;
        self.ctl.workspace.mark_workspace_store_dirty();
        self.ctl.request_app_repaint();
    }

    /// Esc belongs to the top interactive layer. Terminal drawers forward it to their child.
    /// Example: a toast above Help leaves Help as the Escape target.
    pub(super) fn keyboard_layer_can_close_with_escape(&self) -> bool {
        match self.ctl.top_input_layer() {
            Some((_, LayerKind::Terminal | LayerKind::Helix)) => false,
            Some(_) => true,
            None => false,
        }
    }

    pub(super) fn set_center_mode(&mut self, mode: CenterMode) {
        if self.ctl.current_workspace().is_none() {
            return;
        }
        let mode = match mode {
            CenterMode::Terminal => CenterMode::Agent,
            mode => mode,
        };
        self.ctl
            .set_workspace_mode(self.ctl.active_workspace(), mode);
        self.ctl.persist_workspaces();
    }

    pub(super) fn toggle_agent_markdown_center_mode(&mut self) {
        let Some(workspace) = self.ctl.current_workspace_mut() else {
            return;
        };
        let (center_mode, previous_center_mode) =
            agent_markdown_toggle_modes(workspace.center_mode, workspace.previous_center_mode);
        workspace.previous_center_mode = previous_center_mode;
        self.ctl
            .set_workspace_mode(self.ctl.active_workspace(), center_mode);
        self.ctl.persist_workspaces();
    }

    pub(super) fn close_top_keyboard_layer(&mut self) {
        if let Some((id, _)) = self.ctl.top_input_layer() {
            self.ctl.close_overlay(id);
        }
    }

    pub(super) fn close_input_overlays_for_navigation(&mut self) {
        self.ctl.close_notifications_without_restore();
        self.ctl.close_extra_tools();
        self.ctl.set_layer(LayerKind::Terminal, None);
        self.ctl.set_layer(LayerKind::Helix, None);
        self.queue_frontend_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
    }

    pub(super) fn route_to_agent(&mut self) {
        self.close_input_overlays_for_navigation();
        let Some(workspace) = self.ctl.current_workspace_mut() else {
            return;
        };
        workspace.previous_center_mode = CenterMode::Agent;
        self.ctl
            .replace_workspace_page(self.ctl.active_workspace(), CenterMode::Agent);
        self.ctl.persist_workspaces();
    }

    pub(super) fn route_agent_markdown_shortcut(&mut self) {
        let should_route_to_agent = self.ctl.layer(LayerKind::Notifications).is_some()
            || self.ctl.layer(LayerKind::ExtraTools).is_some()
            || self.ctl.workspace_terminal_drawer_is_open()
            || self.ctl.helix_drawer_is_open();
        if should_route_to_agent {
            self.route_to_agent();
        } else {
            self.toggle_agent_markdown_center_mode();
        }
    }

    pub(super) fn route_to_workspace_terminal_drawer(&mut self) {
        self.ctl.close_notifications_without_restore();
        self.ctl.close_extra_tools();
        self.toggle_workspace_terminal_drawer();
    }

    pub(super) fn toggle_workspace_terminal_drawer(&mut self) {
        if self.ctl.workspace.slots.is_empty() {
            return;
        }
        self.ctl.set_layer(LayerKind::Helix, None);
        let drawer = (!self.ctl.workspace_terminal_drawer_is_open()).then_some(AppLayer::Terminal);
        self.ctl.set_layer(LayerKind::Terminal, drawer);
        self.queue_frontend_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
    }

    /// 切换当前工作区的 Helix 抽屉，例如关闭的抽屉 -> 打开工作区根目录。
    pub(super) fn toggle_helix_drawer(&mut self) {
        if self.ctl.helix_drawer_is_open() {
            self.ctl.set_layer(LayerKind::Helix, None);
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::SyncTerminalEventRepaintFlags,
            ));
        } else if self.ctl.current_workspace().is_some() {
            self.ctl.open_workspace_helix_drawer();
        }
    }

    /// 切换最近 Agent Helix 目标弹窗。
    pub(super) fn toggle_recent_agent_helix_targets_dialog(&mut self) {
        if matches!(
            self.active_app_dialog(),
            Some(AppDialog::RecentAgentHelixTargets)
        ) {
            self.ctl.set_active_app_dialog(None);
            return;
        }
        self.ctl
            .set_active_app_dialog(Some(AppDialog::RecentAgentHelixTargets));
    }

    /// 从最近列表重新打开 Agent Helix 目标。
    pub(super) fn open_recent_agent_helix_target(&mut self, target: RecentHelixTarget) {
        let spec = HelixLaunchSpec {
            workdir: target.workdir,
            file: target.file,
            line: target.line,
        };
        self.ctl.open_terminal_file_helix_drawer(spec);
    }
}
