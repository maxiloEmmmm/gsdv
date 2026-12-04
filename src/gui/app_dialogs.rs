//! 应用级弹窗和设置页业务。
//!
//! 这个模块是 `app.rs` 的子模块，专门承接 modal、settings、help、about
//! 等界面业务；主 app 文件只负责状态拥有、事件调度和顶层渲染编排。

use super::*;
use egui_antd::{TextKind, typography};

/// 根据用户操作提交给 drain 的弹窗变化，例如 Reviewer 草稿更新或工作流确认。
pub(super) enum DialogAction {
    /// 下一份主弹窗草稿与可选按钮动作。
    App {
        target: Option<usize>,
        next: Option<AppDialog>,
        command: Option<DialogCommand>,
    },
    /// 关闭工作流确认层时执行的保存或丢弃动作。
    Quick(Option<DialogCommand>),
    /// 审查草稿、可选分支切换、可选脚本请求。
    Reviewer(
        Option<ReviewerDialog>,
        Option<(ReviewerBranchTarget, BranchInfo)>,
        Option<ReviewerScriptRunRequest>,
    ),
}

/// 主弹窗内的业务操作，例如确认重命名后由 drain 更新文档。
pub(super) enum DialogCommand {
    /// Apply a field confirmed in the addressed node’s settings.
    NmkAgent(PathBuf, String, crate::gui::nmk_model::NmkAgentAction),
    /// Save the model defaults of the workspace that opened the dialog.
    NmkWorkspaceModels(PathBuf, crate::gui::nmk_model::NmkWorkspaceModels),
    Outline(OutlineAction),
    OpenRecentHelixTarget(RecentHelixTarget),
    SaveThenOpen(PathBuf),
    DiscardThenOpen(PathBuf),
    SaveWorkflowThenSelect(WorkflowSelectionTarget, WorkflowTargetOpenMode),
    DiscardWorkflowThenSelect(WorkflowSelectionTarget, WorkflowTargetOpenMode),
    MutateWorkflow(WorkflowMutationRequest),
    CreateMarkdown(PathBuf, String),
    CreateFolder(PathBuf, String),
    RenamePath(PathBuf, String),
    DeletePath(PathBuf, bool),
    CloseWorkspace(usize),
    CloseAgentColumn(usize, String),
    CloseAgent(usize, String),
    RenameAgent(usize, String, String),
    CloseAgentRow(usize, usize),
    AddAgent(
        usize,
        String,
        String,
        AgentKind,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<bool>,
        Option<PathBuf>,
        Option<PathBuf>,
        Option<String>,
    ),
    RestartAgent(usize, AgentSlotId, bool),
    SwitchAgent(usize, AgentSlotId, AgentKind),
    SetAgentModel(usize, AgentSlotId, String),
    SetAgentModelProvider(usize, AgentSlotId, String),
    SetAgentWorkDir(usize, AgentSlotId, String),
    SetAgentHelixWorkDir(usize, AgentSlotId, String),
    ConfirmThemeSwitch(theme::ThemeMode),
    RestartWithoutResume,
    StartCodexAuth,
}

impl AppDialog {
    /// 返回此操作引用的工作区索引，例如从 A 的侧栏确认关闭 B -> B 的索引。
    fn workspace_target_mut(&mut self) -> Option<&mut usize> {
        match self {
            Self::CloseWorkspace { index }
            | Self::CloseAgentColumn { index, .. }
            | Self::CloseAgentSubagent { index, .. }
            | Self::RenameSubagent { index, .. }
            | Self::CloseAgentRow { index, .. }
            | Self::AddSubagent { index, .. }
            | Self::RestartAgent { index, .. }
            | Self::SwitchAgent { index, .. }
            | Self::SetAgentModel { index, .. }
            | Self::SetAgentModelProvider { index, .. }
            | Self::SetAgentWorkDir { index, .. }
            | Self::SetAgentHelixWorkDir { index, .. } => Some(index),
            _ => None,
        }
    }
}

impl GsdvGuiApp {
    /// 清理和重映射关闭工作区关联的浮层，例如关闭索引 0 时原索引 2 的目标变为 1。
    pub(super) fn forget_workspace_overlays(&mut self, removed: usize, path: &Path) {
        self.overlays.retain_mut(|_, entry| {
            if entry.owner.as_deref() == Some(path) {
                return false;
            }
            if let AppLayer::Tui(layer) = &mut entry.layer {
                return layer.forget_workspace(removed);
            }
            if let AppLayer::App(dialog) = &mut entry.layer
                && let Some(target) = dialog.workspace_target_mut()
            {
                if *target == removed {
                    return false;
                }
                if *target > removed {
                    *target -= 1;
                }
            }
            true
        });
    }

    /// Draws the non-modal Agent input translation popup above the composer.
    pub(super) fn agent_input_translation_popup(&self, ctx: &egui::Context) {
        let Some(AppLayer::AgentTranslation { message, .. }) =
            self.layer(LayerKind::AgentTranslation)
        else {
            return;
        };
        let Some(anchor_rect) = self.active_agent_terminal_rect else {
            return;
        };
        let popup_lines = agent_translation_popup_lines(message, anchor_rect.width());
        let pos = egui::pos2(anchor_rect.left(), anchor_rect.top() - 8.0);
        egui::Area::new(egui::Id::unique("agent_input_translation_popup"))
            .interactable(false)
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_width(anchor_rect.width());
                egui_antd::typography_block(
                    ui,
                    egui_antd::TypographyBlock::Preformatted,
                    &popup_lines.join("\n"),
                );
            });
    }

    /// 读取当前工作区的主弹窗，例如 Help -> Some(Help)。
    pub(super) fn active_app_dialog(&self) -> Option<AppDialog> {
        match self.layer(LayerKind::App)? {
            AppLayer::App(dialog) => Some(dialog.clone()),
            _ => None,
        }
    }

    /// 读取工作流二级弹窗，例如未保存切换 -> 确认框。
    pub(super) fn active_workflow_quick_overlay_dialog(&self) -> Option<AppDialog> {
        match self.layer(LayerKind::Quick)? {
            AppLayer::Quick(dialog) => Some(dialog.clone()),
            _ => None,
        }
    }

    /// 在 drain 中更换主弹窗，例如关闭工作流面板会一并关闭其二级确认。
    pub(super) fn set_active_app_dialog(&mut self, dialog: Option<AppDialog>) {
        let was_settings = matches!(
            self.layer(LayerKind::App),
            Some(AppLayer::App(AppDialog::Settings))
        );
        let is_settings = matches!(dialog, Some(AppDialog::Settings));
        if is_settings && !was_settings {
            self.network_settings_dialog_baseline = Some(self.network_settings.clone());
        } else if was_settings && !is_settings {
            self.network_settings_dialog_baseline = None;
        }
        if !matches!(dialog, Some(AppDialog::WorkflowQuickModal)) {
            self.set_workflow_quick_overlay_dialog(None);
        }
        self.set_layer(LayerKind::App, dialog.map(AppLayer::App));
    }

    /// 在工作流面板之上开启或关闭确认层，例如取消 -> 面板草稿保留。
    pub(super) fn set_workflow_quick_overlay_dialog(&mut self, dialog: Option<AppDialog>) {
        self.set_layer(LayerKind::Quick, dialog.map(AppLayer::Quick));
    }

    /// 绘制已打开的主弹窗，例如 Help -> 快捷键列表。
    pub(super) fn app_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.active_app_dialog() else {
            return;
        };
        let Some(id) = self.layer_id(LayerKind::App) else {
            return;
        };
        let mut next_dialog = Some(dialog.clone());
        let mut command = None;
        let screen = ctx.content_rect();

        let modal = self.ant_modal(id);
        let title = app_dialog_title(&dialog, self.app_language);
        let size = match dialog {
            AppDialog::WorkflowQuickModal => Vec2::new(
                (screen.width() * 0.8).min(screen.width().max(1.0)).max(1.0),
                (screen.height() * 0.8)
                    .min(screen.height().max(1.0))
                    .max(1.0),
            ),
            AppDialog::RecentMarkdownOutline { .. } => Vec2::new(620.0, 520.0),
            AppDialog::RecentAgentHelixTargets => Vec2::new(620.0, 420.0),
            AppDialog::CreateMarkdown { .. }
            | AppDialog::CreateFolder { .. }
            | AppDialog::RenamePath { .. } => Vec2::new(460.0, 300.0),
            AppDialog::CloseWorkspace { .. } => Vec2::new(500.0, 280.0),
            AppDialog::CloseAgentColumn { .. }
            | AppDialog::CloseAgentSubagent { .. }
            | AppDialog::CloseAgentRow { .. } => Vec2::new(500.0, 260.0),
            AppDialog::WorkflowUnsavedSwitch { .. } => Vec2::new(500.0, 260.0),
            AppDialog::WorkflowAddProject { .. } | AppDialog::WorkflowAddTask { .. } => {
                Vec2::new(500.0, 260.0)
            }
            AppDialog::WorkflowAddStep { .. } => Vec2::new(520.0, 420.0),
            AppDialog::WorkflowRenameProject { .. }
            | AppDialog::WorkflowRenameTask { .. }
            | AppDialog::WorkflowRenameStep { .. } => Vec2::new(500.0, 260.0),
            AppDialog::WorkflowMergeSteps { .. } => Vec2::new(500.0, 260.0),
            AppDialog::WorkflowDeleteConfirm { .. } => Vec2::new(500.0, 260.0),
            AppDialog::AddSubagent { .. } => Vec2::new(460.0, 580.0),
            AppDialog::RenameSubagent { .. } => Vec2::new(520.0, 240.0),
            AppDialog::RestartAgent { .. } => Vec2::new(500.0, 260.0),
            AppDialog::SwitchAgent { .. } => Vec2::new(520.0, 280.0),
            AppDialog::SetAgentModel { .. }
            | AppDialog::SetAgentModelProvider { .. }
            | AppDialog::SetAgentWorkDir { .. }
            | AppDialog::SetAgentHelixWorkDir { .. } => Vec2::new(520.0, 260.0),
            AppDialog::ConfirmThemeSwitch { .. } => Vec2::new(460.0, 250.0),
            AppDialog::NmkWorkspaceModels { .. } => Vec2::new(620.0, 475.0),
            AppDialog::AgentExitedAbnormally { .. } => Vec2::new(620.0, 340.0),
            AppDialog::Help => Vec2::new(760.0, 640.0),
            AppDialog::Settings => Vec2::new(620.0, 600.0),
            AppDialog::About => Vec2::new(560.0, 460.0),
            AppDialog::CodexAuth => Vec2::new(560.0, 320.0),
            _ => Vec2::new(440.0, 250.0),
        };
        modal.show(ctx, title, size, app_overlay::AppModal::actions_only(), |ui| match dialog.clone() {
                AppDialog::NmkWorkspaceModels { path, mut models } => {
                    let language = self.app_language;
                    ui.columns(3, |columns| {
                        let [agents, codex, claude] = columns else { return; };
                        typography(agents, TextKind::Body, i18n::text(language, "Default Agent"));
                        for (role, value) in [("N", &mut models.agent_n), ("M", &mut models.agent_m), ("K", &mut models.agent_k)] {
                            typography(agents, TextKind::Body, role);
                            settings_select(agents, role, "Inherit", value, &[None, Some(AgentKind::Codex), Some(AgentKind::Claude)], |kind| {
                                kind.map(AgentKind::title).unwrap_or("Inherit")
                            });
                        }
                        for (column, name, fields) in [
                            (codex, "Codex", [("N", &mut models.codex_n), ("M", &mut models.codex_m), ("K", &mut models.codex_k)]),
                            (claude, "Claude", [("N", &mut models.claude_n), ("M", &mut models.claude_m), ("K", &mut models.claude_k)]),
                        ] {
                            typography(column, TextKind::Body, name);
                            for (role, value) in fields {
                                typography(column, TextKind::Body, role);
                                column.add(egui_antd::Input::new(value).width(column.available_width()));
                            }
                        }
                    });
                    ui.columns(2, |columns| {
                        let [codex, claude] = columns else { return; };
                        for (label, effort, default) in [
                            ("Codex N Effort", &mut models.codex_n_effort, "Default (xhigh)"),
                            ("Codex M Effort", &mut models.codex_m_effort, "Default (xhigh)"),
                            ("Codex K Effort", &mut models.codex_k_effort, "Default (high)"),
                        ] {
                            nmk_effort_select(codex, label, AgentKind::Codex, effort, default);
                        }
                        nmk_effort_select(claude, "Claude Effort", AgentKind::Claude, &mut models.claude_effort, "Default (high)");
                    });
                    typography(ui, TextKind::Secondary, i18n::text(language, "Saving changes restarts NMK sessions and resumes unfinished work."));
                    let mut save = false;
                    let mut cancel = false;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        save = primary_action(ui, i18n::text(language, "Save")).clicked();
                        cancel = secondary_action(ui, i18n::text(language, "Cancel")).clicked();
                    });
                    next_dialog = if save {
                        command = Some(DialogCommand::NmkWorkspaceModels(path, models));
                        None
                    } else if cancel {
                        None
                    } else {
                        Some(AppDialog::NmkWorkspaceModels { path, models })
                    };
                }
                AppDialog::NmkAgentSetting { path, id, field, mut value } => {
                    use app_nmk_terminal::NmkField;
                    let language = self.app_language;
                    let mut save = None;
                    if field == NmkField::Restart {
                        typography(ui, TextKind::Body, i18n::text(language, "Resume keeps the stored session id. New clears the stored session and starts fresh."));
                    } else {
                        let input = ui.add(egui_antd::Input::new(&mut value).width(ui.available_width()));
                        if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            save = Some(false);
                        }
                        if matches!(field, NmkField::WorkDir | NmkField::HelixDir)
                            && secondary_action(ui, i18n::text(language, "Browse")).clicked() {
                            let mut picker = rfd::FileDialog::new();
                            if let Some(dir) = work_dir_dialog_start_dir(&value, Some(&path)) {
                                picker = picker.set_directory(dir);
                            }
                            if let Some(dir) = picker.pick_folder() {
                                value = dir.to_string_lossy().into_owned();
                            }
                        }
                        next_dialog = Some(AppDialog::NmkAgentSetting {path:path.clone(),id:id.clone(),field,value:value.clone()});
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if field == NmkField::Restart {
                            if primary_action(ui, i18n::text(language,"Restart Resume")).clicked() { save = Some(true); }
                            if secondary_action(ui, i18n::text(language,"Restart New")).clicked() { save = Some(false); }
                        } else if primary_action(ui, i18n::text(language,"Save")).clicked() {
                            save = Some(false);
                        }
                        if secondary_action(ui, i18n::text(language,"Cancel")).clicked() { next_dialog=None; save=None; }
                    });
                    if let Some(resume) = save {
                        command=Some(DialogCommand::NmkAgent(path,id,field.save(&value,resume)));
                        next_dialog=None;
                    }
                }
                AppDialog::WorkflowQuickModal => {
                    self.workflow_column_modal_surface(ui);
                }
                AppDialog::RecentMarkdownOutline { mut nodes } => {
                    let mut action = None;
                    let selected = self
                        .current_workspace()
                        .and_then(|workspace| workspace.selected_file.clone());
                    let workspace_favorites = self
                        .current_workspace()
                        .map(|workspace| workspace.outline_favorites.clone())
                        .unwrap_or_default();
                    recent_markdown_outline_dialog_content(
                        ui,
                        &mut nodes,
                        selected.as_deref(),
                        &workspace_favorites,
                        &self.global_outline_favorites,
                        &mut action,
                        self.app_language,
                    );
                    if let Some(action) = action {
                        let keep_open = matches!(
                            &action,
                            OutlineAction::ToggleFavorite(_) | OutlineAction::Refresh
                        );
                        command = Some(DialogCommand::Outline(action));
                        next_dialog =
                            keep_open.then_some(AppDialog::RecentMarkdownOutline { nodes });
                    } else {
                        next_dialog = Some(AppDialog::RecentMarkdownOutline { nodes });
                    }
                }
                AppDialog::RecentAgentHelixTargets => {
                    let workspace_path = self
                        .current_workspace()
                        .map(|workspace| workspace.path.clone())
                        .unwrap_or_default();
                    let targets = self
                        .recent_agent_helix_targets
                        .get(self.active_workspace())
                        .cloned()
                        .unwrap_or_default();
                    if targets.is_empty() {
                        ui.centered_and_justified(|ui| {
                            typography(ui, TextKind::Secondary, i18n::text(self.app_language, "No recent Helix targets"));
                        });
                    } else {
                        egui_antd::AntScrollArea::vertical()
                            .max_height((ui.available_height() - 12.0).max(120.0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for target in targets {
                                    let label =
                                        recent_helix_target_label(&workspace_path, &target);
                                    let response = ui.add(egui_antd::Button::new(label).block(true));
                                    if response.clicked() {
                                        command = Some(DialogCommand::OpenRecentHelixTarget(target));
                                        next_dialog = None;
                                    }
                                }
                            });
                    }
                }
                AppDialog::UnsavedSwitch { target } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "You have unsaved changes",
                                ));
                            typography(ui, TextKind::Secondary, i18n::text(
                                self.app_language,
                                "Save before switching files, discard edits, or stay on the current file.",
                            ));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Discard")).clicked()
                        {
                            command = Some(DialogCommand::DiscardThenOpen(target.clone()));
                            next_dialog = None;
                        }
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            command = Some(DialogCommand::SaveThenOpen(target.clone()));
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::WorkflowUnsavedSwitch { target, open_mode } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "You have unsaved workflow changes",
                                ));
                            typography(ui, TextKind::Secondary, i18n::text(
                                self.app_language,
                                "Save both panes before switching, discard edits, or stay here.",
                            ));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Discard")).clicked()
                        {
                            command = Some(DialogCommand::DiscardWorkflowThenSelect(target.clone(), open_mode));
                            next_dialog = None;
                        }
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            command = Some(DialogCommand::SaveWorkflowThenSelect(target.clone(), open_mode));
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::WorkflowAddProject {
                    spec_path,
                    mut key,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "New workflow project"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "KEY"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("project-key")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&response);
                    let request = WorkflowMutationRequest::AddProject {
                        spec_path: spec_path.clone(),
                        project_key: key.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_create = error.is_none();
                    let enter_create = can_create
                        && response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Create")),
                            )
                            .clicked()
                            || enter_create
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowAddProject { spec_path, key });
                    }
                }
                AppDialog::WorkflowAddTask {
                    spec_path,
                    project_key,
                    mut key,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "New workflow task"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "PROJECT"));
                    typography(ui, TextKind::Body, &project_key);
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "KEY"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("task-key")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&response);
                    let request = WorkflowMutationRequest::AddTask {
                        spec_path: spec_path.clone(),
                        project_key: project_key.clone(),
                        task_key: key.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_create = error.is_none();
                    let enter_create = can_create
                        && response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Create")),
                            )
                            .clicked()
                            || enter_create
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowAddTask {
                            spec_path,
                            project_key,
                            key,
                        });
                    }
                }
                AppDialog::WorkflowAddStep {
                    task_path,
                    mut key,
                    mut desc,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "New workflow step"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "TITLE"));
                    let key_response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("Step title")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&key_response);
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "DESC"));
                    ui.add(egui_antd::Input::new(&mut desc).multiline(6).textarea_height(140.0).width(f32::INFINITY));
                    let request = WorkflowMutationRequest::AddStep {
                        task_path: task_path.clone(),
                        key: key.clone(),
                        desc: desc.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_create = error.is_none();
                    let enter_create = can_create
                        && key_response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Create")),
                            )
                            .clicked()
                            || enter_create
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowAddStep {
                            task_path,
                            key,
                            desc,
                        });
                    }
                }
                AppDialog::WorkflowRenameProject {
                    project_path,
                    mut key,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Rename workflow project"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "CURRENT"));
                    typography(ui, TextKind::Body, display_path(&project_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "KEY"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("project-key")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&response);
                    let request = WorkflowMutationRequest::RenameProject {
                        project_path: project_path.clone(),
                        new_key: key.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_save = error.is_none();
                    let enter_save = can_save
                        && response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Save")),
                            )
                            .clicked()
                            || enter_save
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowRenameProject { project_path, key });
                    }
                }
                AppDialog::WorkflowRenameTask {
                    task_path,
                    mut key,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Rename workflow task"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "KEY"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("task-key")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&response);
                    let request = WorkflowMutationRequest::RenameTask {
                        task_path: task_path.clone(),
                        new_key: key.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_save = error.is_none();
                    let enter_save = can_save
                        && response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Save")),
                            )
                            .clicked()
                            || enter_save
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowRenameTask { task_path, key });
                    }
                }
                AppDialog::WorkflowRenameStep {
                    task_path,
                    step_path,
                    mut key,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Rename workflow step"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "KEY"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("step.key")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&response);
                    let request = WorkflowMutationRequest::RenameStep {
                        task_path: task_path.clone(),
                        step_path: step_path.clone(),
                        new_key: key.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_save = error.is_none();
                    let enter_save = can_save
                        && response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Save")),
                            )
                            .clicked()
                            || enter_save
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowRenameStep {
                            task_path,
                            step_path,
                            key,
                        });
                    }
                }
                AppDialog::WorkflowMergeSteps {
                    task_path,
                    step_paths,
                    mut title,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Merge workflow steps"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "TITLE"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut title)
                            .placeholder("Merged step title")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&response);
                    let request = WorkflowMutationRequest::MergeSteps {
                        task_path: task_path.clone(),
                        step_paths: step_paths.clone(),
                        title: title.clone(),
                    };
                    let error = self.workflow_mutation_key_error(&request);
                    if let Some(error) = error.as_ref() {
                        ui.add_space(6.0);
                        typography(ui, TextKind::Warning, error);
                    }
                    ui.add_space(12.0);
                    let can_merge = error.is_none();
                    let enter_merge = can_merge
                        && response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_merge,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Merge")),
                            )
                            .clicked()
                            || enter_merge
                        {
                            command = Some(DialogCommand::MutateWorkflow(request.clone()));
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::WorkflowMergeSteps {
                            task_path,
                            step_paths,
                            title,
                        });
                    }
                }
                AppDialog::WorkflowDeleteConfirm { target } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "Delete workflow item?",
                                ));
                            typography(ui, TextKind::Secondary, &workflow_delete_target_label(&target));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Delete")).clicked() {
                            command = Some(DialogCommand::MutateWorkflow(workflow_delete_target_request(&target)));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CreateMarkdown { dir, mut name } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Create New Markdown File"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Name"));
                    let response = ui.add(egui_antd::Input::new(&mut name).width(f32::INFINITY));
                    keep_focus(&response);
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Common"));
                        for suggestion in MARKDOWN_NAME_SUGGESTIONS {
                            if markdown_name_suggestion_button(ui, suggestion).clicked() {
                                name = (*suggestion).to_string();
                                response.request_focus();
                            }
                        }
                    });
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Location"));
                    typography(ui, TextKind::Body, display_path(&dir));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Create")).clicked() {
                            command = Some(DialogCommand::CreateMarkdown(dir.clone(), name.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::CreateMarkdown { dir, name });
                    }
                }
                AppDialog::CreateFolder { dir, mut name } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Create New Folder"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Name"));
                    let response = ui.add(egui_antd::Input::new(&mut name).width(f32::INFINITY));
                    keep_focus(&response);
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Location"));
                    typography(ui, TextKind::Body, display_path(&dir));
                    let enter_create =
                        response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut create_requested = enter_create;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Create")).clicked() {
                            create_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if create_requested {
                        command = Some(DialogCommand::CreateFolder(dir.clone(), name.clone()));
                        next_dialog = None;
                    }
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::CreateFolder { dir, name });
                    }
                }
                AppDialog::RenamePath { path, mut name } => {
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Rename"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "New name"));
                    ui.add(egui_antd::Input::new(&mut name).width(f32::INFINITY));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Current path"));
                    typography(ui, TextKind::Body, display_path(&path));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Rename")).clicked() {
                            command = Some(DialogCommand::RenamePath(path.clone(), name.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::RenamePath { path, name });
                    }
                }
                AppDialog::DeletePath { path, is_dir } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    if is_dir {
                                        "Delete folder?"
                                    } else {
                                        "Delete markdown file?"
                                    },
                                ));
                            typography(ui, TextKind::Secondary, &display_path(&path));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Delete")).clicked() {
                            command = Some(DialogCommand::DeletePath(path.clone(), is_dir));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CloseWorkspace { index } => {
                    let workspace = self.workspaces.get(index);
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "Close workspace?",
                                ));
                            if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                                typography(ui, TextKind::Secondary, &display_path(&workspace.path));
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text(
                            self.app_language,
                            "This removes the workspace from gsdv and deletes its workspace memo file under ~/.gsdv/workspaces/<workspace-hash>/memo.md. The project directory itself is not deleted.",
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(
                                ui,
                                i18n::text(self.app_language, "Close Workspace"),
                            )
                            .clicked()
                        {
                            command = Some(DialogCommand::CloseWorkspace(index));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CloseAgentColumn { index, column_id } => {
                    let workspace = self.workspaces.get(index);
                    let agent_count = workspace
                        .and_then(|workspace| {
                            workspace
                                .agent_rows
                                .iter()
                                .flat_map(|row| row.columns.iter())
                                .find(|column| column.id == column_id)
                        })
                        .map(|column| {
                            column
                                .tabs
                                .iter()
                                .filter(|slot| matches!(slot, data::AgentColumnSlot::Subagent(_)))
                                .count()
                        })
                        .unwrap_or_default();
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "Close Agent column?",
                                ));
                            if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text_with_arg(
                            self.app_language,
                            "This closes the column and deletes {count} agent(s) in it.",
                            "{count}",
                            agent_count.to_string(),
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(ui, i18n::text(self.app_language, "Close Column"))
                                .clicked()
                        {
                            command = Some(DialogCommand::CloseAgentColumn(index, column_id.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CloseAgentSubagent { index, id } => {
                    let workspace = self.workspaces.get(index);
                    let subagent_name = workspace
                        .and_then(|workspace| {
                            workspace
                                .subagents
                                .iter()
                                .find(|subagent| subagent.id == id)
                        })
                        .map(|subagent| subagent.name.as_str());
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "Close subagent?",
                                ));
                            if let Some(name) = subagent_name {
                                typography(ui, TextKind::Secondary, name);
                            } else if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text(
                            self.app_language,
                            "This closes the subagent and deletes its session state.",
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if subagent_name.is_some()
                            && primary_action(ui, i18n::text(self.app_language, "Close Subagent"))
                                .clicked()
                        {
                            command = Some(DialogCommand::CloseAgent(index, id.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::RenameSubagent {
                    index,
                    id,
                    mut name,
                } => {
                    let workspace = self.workspaces.get(index);
                    let subagent_exists = workspace.is_some_and(|workspace| {
                        workspace
                            .subagents
                            .iter()
                            .any(|subagent| subagent.id == id)
                    });
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Rename subagent"));
                    if let Some(workspace) = workspace {
                        typography(ui, TextKind::Secondary, &workspace.name);
                    }
                    ui.add_space(12.0);
                    let response = ui.add(
                        egui_antd::Input::new(&mut name)
                            .placeholder(i18n::text(self.app_language, "subagent name"))
                            .width(f32::INFINITY),
                    );
                    if response.changed() {
                        next_dialog = Some(AppDialog::RenameSubagent {
                            index,
                            id: id.clone(),
                            name: name.clone(),
                        });
                    }
                    ui.add_space(14.0);
                    let mut save_requested = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Rename")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if save_requested && subagent_exists && !name.trim().is_empty() {
                        command = Some(DialogCommand::RenameAgent(index, id, name));
                        next_dialog = None;
                    }
                }
                AppDialog::CloseAgentRow { index, row_index } => {
                    let workspace = self.workspaces.get(index);
                    let agent_count = workspace
                        .and_then(|workspace| workspace.agent_rows.get(row_index))
                        .map(|row| {
                            row.columns
                                .iter()
                                .flat_map(|column| column.tabs.iter())
                                .filter(|slot| matches!(slot, data::AgentColumnSlot::Subagent(_)))
                                .count()
                        })
                        .unwrap_or_default();
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(self.app_language, "Close Agent row?"));
                            if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text_with_arg(
                            self.app_language,
                            "This closes the row and deletes {count} agent(s) in it.",
                            "{count}",
                            agent_count.to_string(),
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(ui, i18n::text(self.app_language, "Close Row"))
                                .clicked()
                        {
                            command = Some(DialogCommand::CloseAgentRow(index, row_index));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::AddSubagent {
                    index,
                    column_id,
                    mut name,
                    mut agent_kind,
                    mut agent_model,
                    mut agent_model_provider,
                    model_providers,
                    mut agent_effort,
                    mut agent_fast_mode,
                    mut agent_work_dir,
                    mut helix_work_dir,
                    mut session_id,
                } => {
                    egui_antd::AntScrollArea::vertical().id_salt("add-subagent-form").show(ui, |ui| {
                    let workspace = self.workspaces.get(index);
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "New subagent"));
                    if let Some(workspace) = workspace {
                        typography(ui, TextKind::Secondary, &workspace.name);
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "NAME"));
                    let response = ui.add(
                        egui_antd::Input::new(&mut name)
                            .placeholder("reviewer, api-checker, ...")
                            .width(f32::INFINITY),
                    );
                    if response.changed() {
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "AGENT TYPE"));
                    let kinds = AgentKind::all();
                    let labels = kinds.map(|kind| kind.title());
                    let previous_agent_kind = agent_kind;
                    if let Some(choice) = dialog_choice(
                        ui,
                        ("add-subagent-agent-kind", index),
                        i18n::text(self.app_language, "AGENT TYPE"),
                        agent_kind.title(),
                        &labels,
                    ) {
                        agent_kind = kinds[choice];
                    }
                    if agent_kind != previous_agent_kind {
                        if !agent_kind.supports_effort(&agent_effort) {
                            agent_effort.clear();
                        }
                        if !agent_kind.supports_fast_mode() {
                            agent_fast_mode = None;
                        }
                        // A provider name has meaning only within the selected Agent type.
                        agent_model_provider.clear();
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "MODEL (OPTIONAL)",
                    ));
                    let model_response = ui.add(
                        egui_antd::Input::new(&mut agent_model)
                            .placeholder("gpt-5.5, sonnet, ...")
                            .width(f32::INFINITY),
                    );
                    if model_response.changed() {
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    if agent_kind.supports_model_provider() {
                        ui.add_space(10.0);
                        typography(ui, TextKind::Secondary, i18n::text(
                            self.app_language,
                            "MODEL PROVIDER (OPTIONAL)",
                        ));
                        let provider_before = agent_model_provider.clone();
                        agent_model_provider_picker(
                            ui,
                            self.app_language,
                            ("add-subagent-model-provider", index),
                            agent_kind,
                            &mut agent_model_provider,
                            if agent_kind == AgentKind::Claude {
                                &self.claude_provider_names
                            } else {
                                &model_providers
                            },
                        );
                        if agent_model_provider != provider_before {
                            next_dialog = Some(AppDialog::AddSubagent {
                                index,
                                column_id: column_id.clone(),
                                name: name.clone(),
                                agent_kind,
                                agent_model: agent_model.clone(),
                                agent_model_provider: agent_model_provider.clone(),
                                model_providers: model_providers.clone(),
                                agent_effort: agent_effort.clone(),
                                agent_fast_mode,
                                agent_work_dir: agent_work_dir.clone(),
                                helix_work_dir: helix_work_dir.clone(),
                                session_id: session_id.clone(),
                            });
                        }
                    }
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "EFFORT (OPTIONAL)",
                    ));
                    let default_effort = i18n::text(self.app_language, "Default effort");
                    let levels = agent_kind.effort_levels();
                    let labels: Vec<_> = std::iter::once(default_effort)
                        .chain(levels.iter().copied())
                        .collect();
                    if let Some(choice) = dialog_choice(
                        ui,
                        ("add-subagent-agent-effort", index),
                        i18n::text(self.app_language, "EFFORT (OPTIONAL)"),
                        if agent_effort.is_empty() { default_effort } else { &agent_effort },
                        &labels,
                    ) {
                        agent_effort = choice.checked_sub(1).map_or("", |i| levels[i]).to_owned();
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    if agent_kind.supports_fast_mode() {
                        ui.add_space(10.0);
                        typography(ui, TextKind::Secondary, i18n::text(
                            self.app_language,
                            "FAST MODE (OPTIONAL)",
                        ));
                        let labels = [i18n::text(self.app_language, "Default fast mode"), "On", "Off"];
                        let values = [None, Some(true), Some(false)];
                        let current = match agent_fast_mode {
                            None => labels[0],
                            Some(true) => labels[1],
                            Some(false) => labels[2],
                        };
                        if let Some(choice) = dialog_choice(
                            ui,
                            ("add-subagent-agent-fast-mode", index),
                            i18n::text(self.app_language, "FAST MODE (OPTIONAL)"),
                            current,
                            &labels,
                        ) {
                            agent_fast_mode = values[choice];
                            next_dialog = Some(AppDialog::AddSubagent {
                                index,
                                column_id: column_id.clone(),
                                name: name.clone(),
                                agent_kind,
                                agent_model: agent_model.clone(),
                                agent_model_provider: agent_model_provider.clone(),
                                model_providers: model_providers.clone(),
                                agent_effort: agent_effort.clone(),
                                agent_fast_mode,
                                agent_work_dir: agent_work_dir.clone(),
                                helix_work_dir: helix_work_dir.clone(),
                                session_id: session_id.clone(),
                            });
                        }
                    }
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "WORK-DIR (OPTIONAL)",
                    ));
                    let work_dir_response = ui.add(
                        egui_antd::Input::new(&mut agent_work_dir)
                            .placeholder(i18n::text(self.app_language, "empty uses workspace root"))
                            .width(f32::INFINITY),
                    );
                    if work_dir_response.changed() {
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "CODE WORK-DIR (OPTIONAL)",
                    ));
                    let helix_work_dir_response = ui.add(
                        egui_antd::Input::new(&mut helix_work_dir)
                            .placeholder(i18n::text(self.app_language, "extra path lookup for Code"))
                            .width(f32::INFINITY),
                    );
                    if helix_work_dir_response.changed() {
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "SESSION ID (OPTIONAL)",
                    ));
                    let session_response = ui.add(
                        egui_antd::Input::new(&mut session_id)
                            .placeholder(i18n::text(self.app_language, "resume an existing session"))
                            .width(f32::INFINITY),
                    );
                    if session_response.changed() {
                        next_dialog = Some(AppDialog::AddSubagent {
                            index,
                            column_id: column_id.clone(),
                            name: name.clone(),
                            agent_kind,
                            agent_model: agent_model.clone(),
                            agent_model_provider: agent_model_provider.clone(),
                            model_providers: model_providers.clone(),
                            agent_effort: agent_effort.clone(),
                            agent_fast_mode,
                            agent_work_dir: agent_work_dir.clone(),
                            helix_work_dir: helix_work_dir.clone(),
                            session_id: session_id.clone(),
                        });
                    }
                    ui.add_space(14.0);
                    let can_create = workspace.is_some() && !name.trim().is_empty();
                    let enter_create = can_create
                        && (response.has_focus()
                            || model_response.has_focus()
                            || work_dir_response.has_focus()
                            || helix_work_dir_response.has_focus()
                            || session_response.has_focus())
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut create_requested = enter_create;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.app_language, "Create")),
                            )
                            .clicked()
                        {
                            create_requested = true;
                        }
                    });
                    if create_requested {
                        let trimmed_agent_model = agent_model.trim();
                        let agent_model = if trimmed_agent_model.is_empty() {
                            None
                        } else {
                            Some(trimmed_agent_model.to_string())
                        };
                        let trimmed_agent_model_provider = agent_model_provider.trim();
                        let agent_model_provider = if agent_kind.supports_model_provider()
                            && !trimmed_agent_model_provider.is_empty()
                        {
                            Some(trimmed_agent_model_provider.to_string())
                        } else {
                            None
                        };
                        let agent_effort = agent_kind
                            .supports_effort(&agent_effort)
                            .then(|| agent_effort.clone())
                            .filter(|effort| !effort.is_empty());
                        let trimmed_session_id = session_id.trim();
                        let session_id = if trimmed_session_id.is_empty() {
                            None
                        } else {
                            Some(trimmed_session_id.to_string())
                        };
                        let trimmed_agent_work_dir = agent_work_dir.trim();
                        let agent_work_dir = if trimmed_agent_work_dir.is_empty() {
                            None
                        } else {
                            data::normalize_stored_agent_work_dir(Some(PathBuf::from(
                                trimmed_agent_work_dir,
                            )))
                        };
                        let trimmed_helix_work_dir = helix_work_dir.trim();
                        let helix_work_dir = if trimmed_helix_work_dir.is_empty() {
                            None
                        } else {
                            data::normalize_stored_helix_work_dir(Some(PathBuf::from(
                                trimmed_helix_work_dir,
                            )))
                        };
                        command = Some(DialogCommand::AddAgent(
                            index,
                            column_id.clone(),
                            name.trim().to_string(),
                            agent_kind,
                            agent_model,
                            agent_model_provider,
                            agent_effort,
                            agent_kind
                                .supports_fast_mode()
                                .then_some(agent_fast_mode)
                                .flatten(),
                            agent_work_dir,
                            helix_work_dir,
                            session_id,
                        ));
                        next_dialog = None;
                    }
                    });
                }
                AppDialog::RestartAgent { index, slot } => {
                    let workspace = self.agent_metadata_for_slot(index, &slot);
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(self.app_language, "Restart agent?"));
                            if let Some(workspace) = workspace.as_ref() {
                                typography(ui, TextKind::Secondary, &format!(
                                    "{} in {}",
                                    workspace.agent_kind.title(),
                                    workspace.name
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "Resume keeps the stored session id. New clears the stored session and starts fresh.",
                    ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if workspace.is_some()
                            && secondary_action(
                                ui,
                                i18n::text(self.app_language, "Restart New"),
                            )
                            .clicked()
                        {
                            command = Some(DialogCommand::RestartAgent(index, slot.clone(), false));
                            next_dialog = None;
                        }
                        if workspace.is_some()
                            && primary_action(
                                ui,
                                i18n::text(self.app_language, "Restart Resume"),
                            )
                            .clicked()
                        {
                            command = Some(DialogCommand::RestartAgent(index, slot.clone(), true));
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::SwitchAgent {
                    index,
                    slot,
                    next_kind,
                } => {
                    let workspace = self.agent_metadata_for_slot(index, &slot);
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(self.app_language, "Switch agent?"));
                            if let Some(workspace) = workspace.as_ref() {
                                typography(ui, TextKind::Secondary, &format!(
                                    "{} -> {}",
                                    workspace.agent_kind.title(),
                                    next_kind.title()
                                ));
                                typography(ui, TextKind::Secondary, &workspace.name);
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text(
                                self.app_language,
                                "Switching agent type clears this workspace's stored session id and starts a new session.",
                            ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(ui, i18n::text(self.app_language, "Switch")).clicked()
                        {
                            command = Some(DialogCommand::SwitchAgent(index, slot.clone(), next_kind));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::SetAgentModel {
                    index,
                    slot,
                    mut model,
                } => {
                    let workspace = self.agent_metadata_for_slot(index, &slot);
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Agent model"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "MODEL (OPTIONAL)",
                    ));
                    let response = ui.add(
                        egui_antd::Input::new(&mut model)
                            .placeholder(i18n::text(
                                self.app_language,
                                "empty uses global default",
                            ))
                            .width(f32::INFINITY),
                    );
                    if response.changed() {
                        next_dialog = Some(AppDialog::SetAgentModel {
                            index,
                            slot: slot.clone(),
                            model: model.clone(),
                        });
                    }
                    ui.add_space(14.0);
                    let enter_save = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut save_requested = enter_save;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if save_requested {
                        command = Some(DialogCommand::SetAgentModel(index, slot, model));
                        next_dialog = None;
                    }
                }
                AppDialog::SetAgentModelProvider {
                    index,
                    slot,
                    mut model_provider,
                    model_providers,
                } => {
                    let workspace = self.agent_metadata_for_slot(index, &slot);
                    let kind = workspace.as_ref().map_or(AgentKind::Codex, |item| item.agent_kind);
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Agent model provider"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "MODEL PROVIDER (OPTIONAL)",
                    ));
                    let provider_before = model_provider.clone();
                    let response = agent_model_provider_picker(
                        ui,
                        self.app_language,
                        ("set-agent-model-provider", index),
                        kind,
                        &mut model_provider,
                        &model_providers,
                    );
                    if response.changed() || model_provider != provider_before {
                        next_dialog = Some(AppDialog::SetAgentModelProvider {
                            index,
                            slot: slot.clone(),
                            model_provider: model_provider.clone(),
                            model_providers: model_providers.clone(),
                        });
                    }
                    ui.add_space(14.0);
                    let enter_save = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut save_requested = enter_save;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if save_requested {
                        command = Some(DialogCommand::SetAgentModelProvider(index, slot, model_provider));
                        next_dialog = None;
                    }
                }
                AppDialog::SetAgentWorkDir {
                    index,
                    slot,
                    mut work_dir,
                } => {
                    let workspace = self.agent_metadata_for_slot(index, &slot);
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Agent work-dir"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "WORK-DIR (OPTIONAL)",
                    ));
                    let mut picked_work_dir = None;
                    let response = ui
                        .horizontal(|ui| {
                            let response = ui.add(
                                egui_antd::Input::new(&mut work_dir)
                                    .placeholder(i18n::text(
                                        self.app_language,
                                        "empty uses workspace root",
                                    ))
                                    .width((ui.available_width() - 96.0).max(160.0)),
                            );
                            if secondary_action(ui, i18n::text(self.app_language, "Choose..."))
                                .clicked()
                            {
                                let start_dir = work_dir_dialog_start_dir(
                                    &work_dir,
                                    workspace.as_ref().map(|workspace| workspace.path.as_path()),
                                );
                                let mut dialog =
                                    rfd::FileDialog::new().set_title("Agent work-dir");
                                if let Some(start_dir) = start_dir {
                                    dialog = dialog.set_directory(start_dir);
                                }
                                if let Some(path) = dialog.pick_folder() {
                                    picked_work_dir = Some(path.to_string_lossy().to_string());
                                }
                            }
                            response
                        })
                        .inner;
                    if let Some(path) = picked_work_dir {
                        work_dir = path;
                        next_dialog = Some(AppDialog::SetAgentWorkDir {
                            index,
                            slot: slot.clone(),
                            work_dir: work_dir.clone(),
                        });
                    }
                    if response.changed() {
                        next_dialog = Some(AppDialog::SetAgentWorkDir {
                            index,
                            slot: slot.clone(),
                            work_dir: work_dir.clone(),
                        });
                    }
                    ui.add_space(14.0);
                    let enter_save = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut save_requested = enter_save;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if save_requested {
                        command = Some(DialogCommand::SetAgentWorkDir(index, slot, work_dir));
                        next_dialog = None;
                    }
                }
                AppDialog::SetAgentHelixWorkDir {
                    index,
                    slot,
                    mut work_dir,
                } => {
                    let workspace = self.agent_metadata_for_slot(index, &slot);
                    typography(ui, TextKind::Strong, i18n::text(self.app_language, "Code work-dir"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "CODE WORK-DIR (OPTIONAL)",
                    ));
                    let mut picked_work_dir = None;
                    let response = ui
                        .horizontal(|ui| {
                            let response = ui.add(
                                egui_antd::Input::new(&mut work_dir)
                                    .placeholder(i18n::text(
                                        self.app_language,
                                        "extra path lookup for Code",
                                    ))
                                    .width((ui.available_width() - 96.0).max(160.0)),
                            );
                            if secondary_action(ui, i18n::text(self.app_language, "Choose..."))
                                .clicked()
                            {
                                let start_dir = work_dir_dialog_start_dir(
                                    &work_dir,
                                    workspace.as_ref().map(|workspace| workspace.path.as_path()),
                                );
                                let mut dialog = rfd::FileDialog::new().set_title(i18n::text(
                                    self.app_language,
                                    "Code work-dir",
                                ));
                                if let Some(start_dir) = start_dir {
                                    dialog = dialog.set_directory(start_dir);
                                }
                                if let Some(path) = dialog.pick_folder() {
                                    picked_work_dir = Some(path.to_string_lossy().to_string());
                                }
                            }
                            response
                        })
                        .inner;
                    if let Some(path) = picked_work_dir {
                        work_dir = path;
                        next_dialog = Some(AppDialog::SetAgentHelixWorkDir {
                            index,
                            slot: slot.clone(),
                            work_dir: work_dir.clone(),
                        });
                    }
                    if response.changed() {
                        next_dialog = Some(AppDialog::SetAgentHelixWorkDir {
                            index,
                            slot: slot.clone(),
                            work_dir: work_dir.clone(),
                        });
                    }
                    ui.add_space(14.0);
                    let enter_save = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut save_requested = enter_save;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if save_requested {
                        command = Some(DialogCommand::SetAgentHelixWorkDir(index, slot, work_dir));
                        next_dialog = None;
                    }
                }
                AppDialog::ConfirmThemeSwitch { next_mode } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(self.app_language, "Switch theme?"));
                            typography(ui, TextKind::Secondary, &i18n::text_with_arg(
                                self.app_language,
                                "The active agent will gracefully exit, then resume so it can reload terminal colors for {mode} mode.",
                                "{mode}",
                                theme_mode_label(next_mode),
                            ));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Switch")).clicked() {
                            command = Some(DialogCommand::ConfirmThemeSwitch(next_mode));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::AgentExitedAbnormally { exit } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.app_language,
                                    "Agent exited abnormally",
                                ));
                            typography(ui, TextKind::Secondary, &i18n::text_with_arg(
                                self.app_language,
                                "The embedded agent process ended with {status}. You can try the same command outside gsdv to inspect the failure.",
                                "{status}",
                                &exit.status,
                            ));
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.app_language, "Command"));
                    egui_antd::typography_block(ui, egui_antd::TypographyBlock::Preformatted, &exit.command);
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.app_language,
                        "If you confirm, gsdv will start this workspace's agent again without resume. Cancel leaves the terminal as-is.",
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(
                            ui,
                            i18n::text(self.app_language, "Start Without Resume"),
                        )
                        .clicked()
                        {
                            command = Some(DialogCommand::RestartWithoutResume);
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::Help => {
                    help_dialog_content(
                        ui,
                        current_help_area(
                            self.current_workspace(),
                            self.workspace_terminal_drawer_is_open(),
                            self.reviewer_helix_drawer_is_open(),
                            self.layer(LayerKind::Notifications).is_some(),
                        ),
                        self.app_language,
                    );
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Close")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::Settings => {
                    let language = self.app_language;
                    let footer_height = 40.0;
                    egui_antd::AntScrollArea::vertical()
                        .id_salt("settings-dialog-scroll")
                        .max_height((ui.available_height() - footer_height).max(120.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                            settings_row(
                                ui,
                                i18n::text(language, "Theme"),
                                i18n::text(language, match self.theme_mode {
                                    theme::ThemeMode::Light => "Light",
                                    theme::ThemeMode::Dark => "Dark",
                                }),
                            );
                            settings_row(
                                ui,
                                i18n::text(language, "Terminal backend"),
                                "alacritty_terminal",
                            );
                            settings_row(
                                ui,
                                i18n::text(language, "Workspace persistence"),
                                "~/.gsdv/store",
                            );
                            settings_row(
                                ui,
                                i18n::text(language, "Agent status"),
                                "live hook events (memory only)",
                            );
                            ui.add_space(6.0);
                            if language_settings_editor(ui, &mut self.app_language) {
                                i18n::apply_component_locale(ui.ctx(), self.app_language);
                                self.pending_language_settings_save = true;
                            }
                            if default_agent_settings_editor(
                                ui,
                                &mut self.default_agent_kind,
                                language,
                            ) {
                                self.agent_launch.kind = self.default_agent_kind;
                                self.pending_default_agent_kind_save = true;
                            }
                            if codex_auth_settings_editor(ui, &self.codex_auth, language) {
                                command = Some(DialogCommand::StartCodexAuth);
                                next_dialog = Some(AppDialog::CodexAuth);
                            }
                            ui.add_space(6.0);
                            let previous_remote_settings =
                                self.runtime_settings.remote_server_settings();
                            if runtime_settings_editor(ui, &mut self.runtime_settings, language) {
                                self.pending_runtime_settings_save = true;
                                if previous_remote_settings
                                    != self.runtime_settings.remote_server_settings()
                                {
                                    self.pending_remote_server_restart = true;
                                }
                            }
                            ui.add_space(6.0);
                            if font_settings_editor(
                                ui,
                                &mut self.font_settings,
                                &self.system_fonts,
                                &mut self.default_font_filter,
                                &mut self.default_fallback_font_filter,
                                &mut self.agent_font_filter,
                                &mut self.agent_fallback_font_filter,
                                &mut self.terminal_font_filter,
                                &mut self.terminal_fallback_font_filter,
                                &mut self.editor_font_filter,
                                &mut self.editor_fallback_font_filter,
                                language,
                            ) {
                                self.pending_font_settings_save = true;
                            }
                            ui.add_space(6.0);
                            if network_settings_editor(ui, &mut self.network_settings, language) {
                                self.pending_network_settings_save = true;
                            }
                            ui.add_space(6.0);
                            if network_settings_changed_since(
                                self.network_settings_dialog_baseline.as_ref(),
                                &self.network_settings,
                            ) {
                                egui_antd::typography(ui, egui_antd::TextKind::Warning, i18n::text(
                                            language,
                                            "Proxy changes are saved. Close Settings to restart open terminals, agents, and Helix sessions immediately.",
                                        ));
                            } else {
                                egui_antd::typography(ui, egui_antd::TextKind::Secondary, i18n::text(
                                    language,
                                    "Proxy changes apply when terminal-backed sessions start.",
                                ));
                            }
                        });
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        ui.horizontal(|ui| {
                            if secondary_action(ui, i18n::text(language, "About")).clicked() {
                                next_dialog = Some(AppDialog::About);
                            }
                            if primary_action(ui, i18n::text(language, "Close")).clicked() {
                                next_dialog = None;
                            }
                        });
                    });
                }
                AppDialog::About => {
                    about_dialog_content(ui);
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Close")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CodexAuth => {
                    codex_auth_dialog_content(ui, &self.codex_auth, self.app_language);
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        ui.horizontal(|ui| {
                            if !self.codex_auth.in_flight
                                && secondary_action(
                                    ui,
                                    i18n::text(self.app_language, "Settings"),
                                )
                                .clicked()
                            {
                                next_dialog = Some(AppDialog::Settings);
                            }
                            if primary_action(
                                ui,
                                if self.codex_auth.in_flight {
                                    i18n::text(self.app_language, "Waiting")
                                } else {
                                    i18n::text(self.app_language, "Close")
                                },
                            )
                            .clicked()
                                && !self.codex_auth.in_flight
                            {
                                next_dialog = Some(AppDialog::Settings);
                            }
                        });
                    });
                }
                AppDialog::Message { message, .. } => {
                    egui_antd::AntScrollArea::vertical()
                        .max_height((ui.available_height() - 42.0).max(80.0))
                        .show(ui, |ui| {
                            typography(ui, TextKind::Body, message);
                        });
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "OK")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
            });

        if next_dialog.as_ref() != Some(&dialog) || command.is_some() {
            self.queue_app_event(AppEvent::DialogAction(
                id,
                DialogAction::App {
                    target: dialog.workspace_target_mut().map(|index| *index),
                    next: next_dialog,
                    command,
                },
            ));
        }
    }

    /// 绘制独立的工作流二级确认层，例如 Cancel -> 保留底下的工作流面板。
    pub(super) fn quick_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.layer_id(LayerKind::Quick) else {
            return;
        };
        let mut close = false;
        let mut command = None;
        if let Some(AppDialog::WorkflowUnsavedSwitch { target, open_mode }) =
            self.active_workflow_quick_overlay_dialog()
        {
            let overlay_dialog = AppDialog::WorkflowUnsavedSwitch {
                target: target.clone(),
                open_mode,
            };
            self.ant_modal(id).show(
                ctx,
                app_dialog_title(&overlay_dialog, self.app_language),
                Vec2::new(500.0, 260.0),
                app_overlay::AppModal::actions_only(),
                |ui| {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                        typography(ui, TextKind::Strong, i18n::text(
                                self.app_language,
                                "You have unsaved workflow changes",
                            ));
                        typography(ui, TextKind::Secondary, i18n::text(
                            self.app_language,
                            "Save both panes before switching, discard edits, or stay here.",
                        ));
                    });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            close = true;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Discard")).clicked()
                        {
                            command = Some(DialogCommand::DiscardWorkflowThenSelect(
                                target.clone(),
                                open_mode,
                            ));
                            close = true;
                        }
                        if primary_action(ui, i18n::text(self.app_language, "Save")).clicked() {
                            command = Some(DialogCommand::SaveWorkflowThenSelect(
                                target.clone(),
                                open_mode,
                            ));
                            close = true;
                        }
                    });
                },
            );
        }

        if close {
            self.queue_app_event(AppEvent::DialogAction(id, DialogAction::Quick(command)));
        }
    }

    /// 消费窗口草稿和按钮动作。例：Confirm -> 关闭相同实例并派发操作。
    pub(super) fn apply_dialog_action(
        &mut self,
        ctx: &egui::Context,
        id: uiloop::OverlayId,
        action: DialogAction,
    ) {
        // 排队期间工作区可能切换，或者原来的窗口已被替换。
        // 按实例核对，避免把旧输入应用到刚打开的新窗口。
        if self.top_input_layer().is_none_or(|(top, _)| top != id) {
            return;
        }
        match action {
            DialogAction::App {
                target,
                next,
                command,
            } => {
                // 关闭其它工作区可能在绘制和 drain 之间压紧索引；此时下一帧将给出新目标。
                let Some(ScopedLayer {
                    layer: AppLayer::App(dialog),
                    ..
                }) = self.overlays.get_mut(id)
                else {
                    return;
                };
                if dialog.workspace_target_mut().map(|index| *index) != target {
                    return;
                }

                let same_form = matches!((self.layer(LayerKind::App), &next),
                    (Some(AppLayer::App(old)), Some(new)) if std::mem::discriminant(old) == std::mem::discriminant(new));
                let restart_network = matches!(
                    self.layer(LayerKind::App),
                    Some(AppLayer::App(AppDialog::Settings))
                ) && !matches!(next, Some(AppDialog::Settings))
                    && network_settings_changed_since(
                        self.network_settings_dialog_baseline.as_ref(),
                        &self.network_settings,
                    );
                if same_form && let Some(next) = next {
                    self.overlays.get_mut(id).unwrap().layer = AppLayer::App(next);
                } else {
                    self.set_active_app_dialog(next);
                }
                if restart_network {
                    self.restart_open_terminal_hosts_for_network_settings(ctx);
                }
                if let Some(command) = command {
                    self.apply_dialog_command(ctx, command);
                }
                if !matches!(
                    self.layer(LayerKind::App),
                    Some(AppLayer::App(AppDialog::AddSubagent { .. }))
                ) {
                    self.pending_workflow_agent_binding = None;
                }
            }
            DialogAction::Quick(command) => {
                self.set_workflow_quick_overlay_dialog(None);
                if let Some(command) = command {
                    self.apply_dialog_command(ctx, command);
                }
            }
            DialogAction::Reviewer(next, branch, script) => {
                let same_form = matches!((self.layer(LayerKind::Reviewer), &next),
                    (Some(AppLayer::Reviewer(old)), Some(new)) if std::mem::discriminant(old) == std::mem::discriminant(new));
                if same_form && let Some(next) = next {
                    self.overlays.get_mut(id).unwrap().layer = AppLayer::Reviewer(next);
                } else {
                    self.set_active_reviewer_dialog(next);
                }
                if let Some((repo, branch)) = branch {
                    self.confirm_reviewer_branch_switch(ctx, repo, branch);
                }
                if let Some(request) = script {
                    self.run_reviewer_script(request);
                }
            }
        }
    }

    /// 执行通过实例校验的按钮动作，例如 Save -> 保存文档并切换。
    fn apply_dialog_command(&mut self, ctx: &egui::Context, command: DialogCommand) {
        match command {
            DialogCommand::NmkAgent(path, id, action) => {
                self.queue_app_event(AppEvent::NmkAgentAction(path, id, action))
            }
            DialogCommand::NmkWorkspaceModels(path, models) => {
                self.queue_app_event(AppEvent::NmkWorkspaceModels(path, models));
            }
            DialogCommand::Outline(action) => {
                self.handle_outline_action(ctx, action);
            }
            DialogCommand::OpenRecentHelixTarget(target) => {
                self.open_recent_agent_helix_target(ctx, target);
            }
            DialogCommand::SaveThenOpen(target) => {
                self.save_active_document();
                if self
                    .active_document()
                    .is_none_or(|document| document.save_error.is_none())
                {
                    self.open_file_now(target);
                }
            }
            DialogCommand::DiscardThenOpen(target) => {
                self.discard_and_open_file(target);
            }
            DialogCommand::SaveWorkflowThenSelect(target, open_mode) => {
                self.save_active_workflow_step_with_mode(ctx, Some(target), open_mode);
            }
            DialogCommand::DiscardWorkflowThenSelect(target, open_mode) => {
                self.open_workflow_target_now_with_mode(ctx, target, open_mode);
            }
            DialogCommand::MutateWorkflow(request) => {
                self.request_workflow_mutation(ctx, request);
            }
            DialogCommand::CreateMarkdown(dir, name) => {
                self.create_markdown_file(dir, name);
            }
            DialogCommand::CreateFolder(dir, name) => {
                self.create_folder(dir, name);
            }
            DialogCommand::RenamePath(path, name) => {
                self.rename_path(path, name);
            }
            DialogCommand::DeletePath(path, is_dir) => {
                self.delete_outline_path(path, is_dir);
            }
            DialogCommand::CloseWorkspace(index) => {
                self.close_workspace(ctx, index);
            }
            DialogCommand::CloseAgentColumn(index, column_id) => {
                self.remove_agent_column(ctx, index, &column_id);
            }
            DialogCommand::CloseAgent(index, id) => {
                self.remove_subagent(ctx, index, &id);
            }
            DialogCommand::RenameAgent(index, id, name) => {
                self.rename_subagent(index, &id, name);
            }
            DialogCommand::CloseAgentRow(index, row_index) => {
                self.remove_agent_row(ctx, index, row_index);
            }
            DialogCommand::AddAgent(
                index,
                column_id,
                name,
                agent_kind,
                agent_model,
                agent_model_provider,
                agent_effort,
                agent_fast_mode,
                agent_work_dir,
                helix_work_dir,
                session_id,
            ) => {
                let workflow_binding = self
                    .pending_workflow_agent_binding
                    .take()
                    .filter(|(binding_index, _)| *binding_index == index)
                    .map(|(_, binding)| binding);
                if let Some(binding) = workflow_binding {
                    self.add_workflow_agent(
                        ctx,
                        index,
                        binding,
                        name,
                        agent_kind,
                        agent_model,
                        agent_model_provider,
                        agent_effort,
                        agent_fast_mode,
                        agent_work_dir,
                        helix_work_dir,
                        session_id,
                    );
                } else {
                    self.add_subagent(
                        ctx,
                        index,
                        column_id,
                        name,
                        agent_kind,
                        agent_model,
                        agent_model_provider,
                        agent_effort,
                        agent_fast_mode,
                        agent_work_dir,
                        helix_work_dir,
                        session_id,
                    );
                }
            }
            DialogCommand::RestartAgent(index, slot, resume) => {
                self.restart_agent_slot(ctx, index, slot, resume);
            }
            DialogCommand::SwitchAgent(index, slot, next_kind) => {
                self.switch_agent_slot_kind(ctx, index, slot, next_kind);
            }
            DialogCommand::SetAgentModel(index, slot, model) => {
                self.set_agent_slot_model(ctx, index, slot, model);
            }
            DialogCommand::SetAgentModelProvider(index, slot, model_provider) => {
                self.set_agent_slot_model_provider(ctx, index, slot, model_provider);
            }
            DialogCommand::SetAgentWorkDir(index, slot, work_dir) => {
                self.set_agent_slot_work_dir(ctx, index, slot, work_dir);
            }
            DialogCommand::SetAgentHelixWorkDir(index, slot, work_dir) => {
                self.set_agent_slot_helix_work_dir(index, slot, work_dir);
            }
            DialogCommand::ConfirmThemeSwitch(mode) => {
                self.apply_theme_switch(ctx, mode);
                self.restart_active_agent_after_theme_switch(ctx);
            }
            DialogCommand::RestartWithoutResume => {
                self.restart_active_agent_without_resume(ctx);
            }
            DialogCommand::StartCodexAuth => self.spawn_codex_auth_task(ctx),
        }
    }

    /// 返回当前工作区的审查弹窗，例如分支选择器。
    pub(super) fn active_reviewer_dialog(&self) -> Option<ReviewerDialog> {
        match self.layer(LayerKind::Reviewer)? {
            AppLayer::Reviewer(dialog) => Some(dialog.clone()),
            _ => None,
        }
    }

    /// 在 drain 中迁移审查弹窗，例如分支列表 -> 分支确认框。
    pub(super) fn set_active_reviewer_dialog(&mut self, dialog: Option<ReviewerDialog>) {
        self.set_layer(LayerKind::Reviewer, dialog.map(AppLayer::Reviewer));
    }

    pub(super) fn open_reviewer_branch_dialog(&mut self, ctx: &egui::Context) {
        let Some(adapter) = self.active_reviewer_adapter_mut() else {
            self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
                title: "Branch".to_string(),
                message: i18n::text(
                    self.app_language,
                    "Reviewer is not loaded for this workspace.",
                )
                .to_string(),
            }));
            return;
        };
        let Some(repo) = adapter.selected_branch_target() else {
            self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
                title: "Branch".to_string(),
                message: i18n::text(self.app_language, "No repository is selected.").to_string(),
            }));
            return;
        };
        self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
            title: "Branch".to_string(),
            message: i18n::text_with_arg(
                self.app_language,
                "Loading branches for {repo}...",
                "{repo}",
                &repo.label,
            ),
        }));
        self.spawn_reviewer_branch_choices_task(ctx, repo);
    }

    pub(super) fn confirm_reviewer_branch_switch(
        &mut self,
        ctx: &egui::Context,
        repo: ReviewerBranchTarget,
        branch: BranchInfo,
    ) {
        self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
            title: "Branch".to_string(),
            message: i18n::text(self.app_language, "Switching {repo} to {branch}...")
                .replace("{repo}", &repo.label)
                .replace("{branch}", &branch.label),
        }));
        self.spawn_reviewer_branch_switch_task(ctx, repo, branch);
    }

    pub(super) fn reviewer_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.active_reviewer_dialog() else {
            return;
        };

        let mut next_dialog = Some(dialog.clone());
        let Some(id) = self.layer_id(LayerKind::Reviewer) else {
            return;
        };
        let mut branch_switch: Option<(ReviewerBranchTarget, BranchInfo)> = None;
        let mut script_run_request: Option<ReviewerScriptRunRequest> = None;

        let modal = self.ant_modal(id);
        let title = reviewer_dialog_title(&dialog, self.app_language);
        let size = match dialog {
            ReviewerDialog::BranchList { .. } => Vec2::new(520.0, 560.0),
            ReviewerDialog::BranchConfirm { .. } => Vec2::new(460.0, 300.0),
            _ => Vec2::new(460.0, 240.0),
        };
        modal.show(
            ctx,
            title,
            size,
            app_overlay::AppModal::actions_only(),
            |ui| match dialog.clone() {
                ReviewerDialog::Message { message, .. } => {
                    typography(ui, TextKind::Body, message);
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "OK")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                ReviewerDialog::Dirty { repo, message } => {
                    egui_antd::alert(
                        ui,
                        egui_antd::Status::Error,
                        i18n::text(self.app_language, "Uncommitted changes"),
                        i18n::text(
                            self.app_language,
                            "Commit, stash, or discard changes before switching branches.",
                        ),
                        false,
                    );
                    ui.add_space(12.0);
                    reviewer_kv(ui, i18n::text(self.app_language, "Repository"), &repo.label);
                    typography(ui, TextKind::Secondary, &message);
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "OK")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                ReviewerDialog::BranchList {
                    repo,
                    current,
                    branches,
                    selected,
                    mut filter,
                    mut visible,
                } => {
                    ui.horizontal(|ui| {
                        typography(
                            ui,
                            TextKind::Secondary,
                            i18n::text(self.app_language, "Repository"),
                        );
                        typography(ui, TextKind::Strong, &repo.label);
                    });
                    ui.horizontal(|ui| {
                        typography(
                            ui,
                            TextKind::Secondary,
                            i18n::text(self.app_language, "Current"),
                        );
                        typography(ui, TextKind::Body, &current);
                    });
                    ui.add_space(14.0);
                    let filter_response = ui.add(
                        egui_antd::Input::new(&mut filter)
                            .placeholder(i18n::text(self.app_language, "Filter branches..."))
                            .width(f32::INFINITY),
                    );
                    if filter_response.changed() {
                        visible = filtered_branch_indices(&branches, &filter);
                    }
                    ui.add_space(10.0);
                    egui_antd::AntScrollArea::vertical()
                        .id_salt("reviewer-branch-list")
                        .max_height(340.0)
                        .show(ui, |ui| {
                            for index in visible.iter().copied() {
                                let Some(branch) = branches.get(index) else {
                                    continue;
                                };
                                let active = index == selected;
                                let button =
                                    egui_antd::Button::new(branch.label.as_str()).block(true);
                                let button = if active {
                                    button
                                        .color(egui_antd::ButtonColor::Primary)
                                        .variant(egui_antd::ButtonVariant::Filled)
                                } else {
                                    button.variant(egui_antd::ButtonVariant::Text)
                                };
                                let response = ui.add(button);
                                if response.clicked() {
                                    next_dialog = Some(ReviewerDialog::BranchList {
                                        repo: repo.clone(),
                                        current: current.clone(),
                                        branches: branches.clone(),
                                        selected: index,
                                        filter: filter.clone(),
                                        visible: visible.clone(),
                                    });
                                }
                                if response.double_clicked() {
                                    next_dialog = Some(ReviewerDialog::BranchConfirm {
                                        repo: repo.clone(),
                                        current: current.clone(),
                                        branch: branch.clone(),
                                    });
                                }
                            }
                        });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Switch")).clicked()
                            && let Some(branch) = branches.get(selected).cloned()
                        {
                            next_dialog = Some(ReviewerDialog::BranchConfirm {
                                repo: repo.clone(),
                                current: current.clone(),
                                branch,
                            });
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some()
                        && !matches!(next_dialog, Some(ReviewerDialog::BranchConfirm { .. }))
                    {
                        next_dialog = Some(ReviewerDialog::BranchList {
                            repo,
                            current,
                            branches,
                            selected,
                            filter,
                            visible,
                        });
                    }
                }
                ReviewerDialog::BranchConfirm {
                    repo,
                    current,
                    branch,
                } => {
                    typography(ui, TextKind::Strong, &repo.label);
                    ui.add_space(12.0);
                    reviewer_kv(ui, i18n::text(self.app_language, "From"), &current);
                    reviewer_kv(ui, i18n::text(self.app_language, "To"), &branch.label);
                    ui.add_space(16.0);
                    typography(
                        ui,
                        TextKind::Secondary,
                        i18n::text(
                            self.app_language,
                            "Switching branches will reload reviewer data for this workspace.",
                        ),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Confirm")).clicked() {
                            branch_switch = Some((repo.clone(), branch.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Back")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                ReviewerDialog::ScriptConfirm { request } => {
                    typography(
                        ui,
                        TextKind::Strong,
                        i18n::text_with_arg(
                            self.app_language,
                            "Run {script}?",
                            "{script}",
                            &request.script.label,
                        ),
                    );
                    if let Some(tip) = request.script.tip.as_deref() {
                        ui.add_space(8.0);
                        typography(ui, TextKind::Secondary, tip);
                    }
                    ui.add_space(14.0);
                    reviewer_kv(
                        ui,
                        i18n::text(self.app_language, "Repository"),
                        &request.target.label,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.app_language, "Confirm")).clicked() {
                            script_run_request = Some(request.clone());
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
            },
        );

        if next_dialog.as_ref() != Some(&dialog)
            || branch_switch.is_some()
            || script_run_request.is_some()
        {
            self.queue_app_event(AppEvent::DialogAction(
                id,
                DialogAction::Reviewer(next_dialog, branch_switch, script_run_request),
            ));
        }
    }
}

/// 返回 reviewer 弹窗标题，适用于当前语言下的 modal 标题栏。
fn reviewer_dialog_title(dialog: &ReviewerDialog, language: AppLanguage) -> &'static str {
    let title = match dialog {
        ReviewerDialog::Message { title, .. } if title.contains("failed") => "Branch Error",
        ReviewerDialog::Message { .. } => "Branch",
        ReviewerDialog::Dirty { .. } => "Uncommitted Changes",
        ReviewerDialog::BranchList { .. } => "Switch Branch",
        ReviewerDialog::BranchConfirm { .. } => "Confirm Branch Switch",
        ReviewerDialog::ScriptConfirm { .. } => "Confirm Script",
    };
    i18n::text(language, title)
}

/// 返回应用弹窗标题，消息弹窗保留调用方给出的动态标题。
fn app_dialog_title(dialog: &AppDialog, language: AppLanguage) -> &str {
    let title = match dialog {
        AppDialog::NmkAgentSetting { field, .. } => field.title(),
        AppDialog::NmkWorkspaceModels { .. } => "NMK Settings",
        AppDialog::RecentMarkdownOutline { .. } => "Recent Markdown",
        AppDialog::RecentAgentHelixTargets => "Recent Helix Targets",
        AppDialog::UnsavedSwitch { .. } => "Unsaved Changes",
        AppDialog::WorkflowQuickModal => "Workflow",
        AppDialog::WorkflowUnsavedSwitch { .. } => "Unsaved Workflow",
        AppDialog::WorkflowAddProject { .. } => "New Workflow Project",
        AppDialog::WorkflowAddTask { .. } => "New Workflow Task",
        AppDialog::WorkflowAddStep { .. } => "New Workflow Step",
        AppDialog::WorkflowRenameProject { .. }
        | AppDialog::WorkflowRenameTask { .. }
        | AppDialog::WorkflowRenameStep { .. } => "Rename Workflow",
        AppDialog::WorkflowMergeSteps { .. } => "Merge Workflow Steps",
        AppDialog::WorkflowDeleteConfirm { .. } => "Confirm Workflow Delete",
        AppDialog::CreateMarkdown { .. } => "Create Markdown",
        AppDialog::CreateFolder { .. } => "Create Folder",
        AppDialog::RenamePath { .. } => "Rename",
        AppDialog::DeletePath { .. } => "Confirm Delete",
        AppDialog::CloseWorkspace { .. } => "Close Workspace",
        AppDialog::CloseAgentColumn { .. } => "Close Agent Column",
        AppDialog::CloseAgentSubagent { .. } => "Close Subagent",
        AppDialog::RenameSubagent { .. } => "Rename subagent",
        AppDialog::CloseAgentRow { .. } => "Close Agent Row",
        AppDialog::AddSubagent { .. } => "Add Subagent",
        AppDialog::RestartAgent { .. } => "Restart Agent",
        AppDialog::SwitchAgent { .. } => "Switch Agent",
        AppDialog::SetAgentModel { .. } => "Agent model",
        AppDialog::SetAgentModelProvider { .. } => "Agent model provider",
        AppDialog::SetAgentWorkDir { .. } => "Agent work-dir",
        AppDialog::SetAgentHelixWorkDir { .. } => "Code work-dir",
        AppDialog::ConfirmThemeSwitch { .. } => "Switch Theme",
        AppDialog::AgentExitedAbnormally { .. } => "Agent Exited",
        AppDialog::Help => "Help",
        AppDialog::Settings => "Settings",
        AppDialog::About => "About gsdv",
        AppDialog::CodexAuth => "Codex Auth",
        AppDialog::Message { title, .. } => return title,
    };
    i18n::text(language, title)
}

/// 生成最近 Helix 目标行文案，仅用于 modal 展示。
pub(super) fn recent_helix_target_label(
    workspace_path: &Path,
    target: &RecentHelixTarget,
) -> String {
    let workdir_label = target
        .workdir
        .strip_prefix(workspace_path)
        .ok()
        .map(|path| {
            if path.as_os_str().is_empty() {
                ".".to_string()
            } else {
                path.display().to_string()
            }
        })
        .unwrap_or_else(|| target.workdir.display().to_string());
    let Some(file) = target.file.as_ref() else {
        return format!("[{workdir_label}]");
    };
    let file = file
        .strip_prefix(&target.workdir)
        .or_else(|_| file.strip_prefix(workspace_path))
        .unwrap_or(file.as_path());
    let file_label = match target.line {
        Some(line) => format!("{}:{line}", file.display()),
        None => file.display().to_string(),
    };
    format!("[{workdir_label}] {file_label}")
}

/// 生成 workflow 删除确认弹窗里的目标说明。
fn workflow_delete_target_label(target: &WorkflowDeleteTarget) -> String {
    match target {
        WorkflowDeleteTarget::Project { project_key, .. } => format!("PROJECT {project_key}"),
        WorkflowDeleteTarget::Task { label, .. } => format!("TASK {label}"),
        WorkflowDeleteTarget::Step { title, .. } => format!("STEP {title}"),
    }
}

/// 将 workflow 删除确认目标转换成文件修改请求。
fn workflow_delete_target_request(target: &WorkflowDeleteTarget) -> WorkflowMutationRequest {
    match target {
        WorkflowDeleteTarget::Project { project_path, .. } => {
            WorkflowMutationRequest::DeleteProject {
                project_path: project_path.clone(),
            }
        }
        WorkflowDeleteTarget::Task { task_path, .. } => WorkflowMutationRequest::DeleteTask {
            task_path: task_path.clone(),
        },
        WorkflowDeleteTarget::Step {
            task_path,
            step_path,
            ..
        } => WorkflowMutationRequest::DeleteStep {
            task_path: task_path.clone(),
            step_path: step_path.clone(),
        },
    }
}

/// Pick a dialog draft value. Example: selecting "On" returns its index once.
fn dialog_choice(
    ui: &mut Ui,
    key: (&str, usize),
    label: &str,
    current: &str,
    labels: &[&str],
) -> Option<usize> {
    let choices: Vec<_> = labels
        .iter()
        .map(|&label| egui_antd::OptionItem {
            label,
            enabled: true,
        })
        .collect();
    let mut value = labels.iter().position(|&label| label == current);
    let response = egui_antd::select_inline(
        ui,
        ui.make_persistent_id(key),
        label,
        &choices,
        &mut value,
        egui_antd::SelectOptions {
            placeholder: current,
            ..Default::default()
        },
        egui_antd::SelectPresentation {
            field_width: Some(ui.available_width()),
            ..Default::default()
        },
    );
    response.changed().then_some(value).flatten()
}

fn reviewer_kv(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        typography(ui, TextKind::Secondary, label);
        typography(ui, TextKind::Strong, value);
    });
}

/// Wraps translation popup text into at most ten single-line rows.
fn agent_translation_popup_lines(message: &str, width: f32) -> Vec<String> {
    let max_chars = ((width - 48.0) / 8.0).floor().max(12.0) as usize;
    let mut lines = Vec::new();
    for raw_line in message.lines() {
        let mut current = String::new();
        for ch in raw_line.chars() {
            current.push(ch);
            if current.chars().count() >= max_chars {
                lines.push(std::mem::take(&mut current));
                if lines.len() == 10 {
                    break;
                }
            }
        }
        if lines.len() == 10 {
            break;
        }
        lines.push(current);
        if lines.len() == 10 {
            break;
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let shown_chars = lines.iter().map(|line| line.chars().count()).sum::<usize>();
    let has_more = message.chars().count() > shown_chars;
    if has_more && let Some(last) = lines.last_mut() {
        truncate_line_with_ellipsis(last, max_chars);
    }
    lines
}

/// Truncates one popup row and appends ASCII ellipsis.
fn truncate_line_with_ellipsis(line: &mut String, max_chars: usize) {
    let keep = max_chars.saturating_sub(3);
    let mut value = line.chars().take(keep).collect::<String>();
    value.push_str("...");
    *line = value;
}

#[derive(Clone, Copy)]
struct HelpShortcut {
    keys: &'static [&'static str],
    action: &'static str,
    area: &'static str,
}

/// Present the shortcut reference by scope. Example: Help from Terminal -> Terminal marked current.
fn help_dialog_content(ui: &mut Ui, active_area: &'static str, language: AppLanguage) {
    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
    typography(
        ui,
        TextKind::Secondary,
        i18n::text_with_arg(
            language,
            "{shortcut} opens this panel. Esc closes it.",
            "{shortcut}",
            help_shortcut_label(),
        ),
    );
    egui_antd::AntScrollArea::vertical()
        .id_salt("help-shortcuts")
        .max_height((ui.available_height() - 38.0).max(60.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            help_scope(
                ui,
                "Global",
                "Whole app",
                active_area == "Global",
                &[
                    HelpShortcut {
                        keys: help_shortcut_keys(),
                        action: "Show keyboard help",
                        area: "Available from every workspace surface",
                    },
                    HelpShortcut {
                        keys: &["Esc"],
                        action: "Close popups or leave Reviewer",
                        area: "Dialog, popup, Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+O"],
                        action: "Add workspace",
                        area: "When text fields are not focused",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+,"],
                        action: "Open settings",
                        area: "When text fields are not focused",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+Shift+P"],
                        action: "Capture an egui screenshot",
                        area: "Whole app",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+K", "Alt+K"],
                        action: "Toggle notifications",
                        area: "Whole app",
                    },
                ],
                language,
            );
            help_scope(
                ui,
                "Notifications",
                "Global output drawer",
                active_area == "Notifications",
                &[
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+K", "Alt+K"],
                        action: "Toggle notifications",
                        area: "Whole app",
                    },
                    HelpShortcut {
                        keys: &["Clear"],
                        action: "Remove all notification lines",
                        area: "Notification drawer",
                    },
                ],
                language,
            );
            help_scope(
                ui,
                "Workspace",
                "Rail, outline, and center tabs",
                active_area == "Workspace",
                &[
                    HelpShortcut {
                        keys: &["Ctrl+`"],
                        action: "Switch Busy workspace",
                        area: "Workspace rail",
                    },
                    HelpShortcut {
                        keys: &["Ctrl+1"],
                        action: "Switch non-Busy workspace",
                        area: "Workspace rail",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+1"],
                        action: "Select main agent",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+2"],
                        action: "Select first subagent",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+3"],
                        action: "Select second subagent",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+4"],
                        action: "Paste recent Markdown diffs to Agent",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+D"],
                        action: "Toggle recent Helix targets",
                        area: "Workspace and terminal drawer",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+Z"],
                        action: "Toggle outline and Work-flow",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+B"],
                        action: "Toggle extra tools",
                        area: "Agent center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+M"],
                        action: "Translate current Agent input",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Alt+N"],
                        action: "Apply last translation to Agent input",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+W", "Alt+W"],
                        action: "Toggle Agent and Markdown",
                        area: "Workspace center",
                    },
                    HelpShortcut {
                        keys: &["Click"],
                        action: "Open files, folders, tabs, and rail entries",
                        area: "Left rail and outline panel",
                    },
                    HelpShortcut {
                        keys: &["Right-click"],
                        action: "Open file and folder actions",
                        area: "Outline panel",
                    },
                ],
                language,
            );
            help_scope(
                ui,
                "Markdown",
                "Editor and preview",
                active_area == "Markdown",
                &[
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+S"],
                        action: "Save active Markdown document",
                        area: "Markdown editor",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+E", "Alt+E"],
                        action: "Toggle editor and preview",
                        area: "Markdown surface",
                    },
                    HelpShortcut {
                        keys: &["Drag left/right"],
                        action: "Switch between preview and editor",
                        area: "Markdown surface",
                    },
                    HelpShortcut {
                        keys: &["Mouse wheel"],
                        action: "Scroll the rendered preview",
                        area: "Preview panel",
                    },
                    HelpShortcut {
                        keys: &["Click Md"],
                        action: "Return to the last Markdown mode",
                        area: "Center tabs",
                    },
                    HelpShortcut {
                        keys: &["F1"],
                        action: "Open recent Markdown outline",
                        area: "Outline panel",
                    },
                ],
                language,
            );
            help_scope(
                ui,
                "Terminal",
                "Embedded terminal surfaces",
                active_area == "Terminal",
                &[
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+T", "Alt+T"],
                        action: "Toggle workspace terminal drawer",
                        area: "Workspace route",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+X", "Alt+X"],
                        action: "Toggle Reviewer Helix drawer",
                        area: "Workspace",
                    },
                    HelpShortcut {
                        keys: &["Alt+D", "Cmd+D"],
                        action: "Send current Helix file line to Agent",
                        area: "Helix drawer",
                    },
                    HelpShortcut {
                        keys: &["Click file:line"],
                        action: "Open terminal file line in Helix",
                        area: "Agent terminal output",
                    },
                    HelpShortcut {
                        keys: &["Type / paste"],
                        action: "Send input to the active terminal process",
                        area: "Agent, workspace terminal, Helix drawer",
                    },
                ],
                language,
            );
            help_scope(
                ui,
                "Reviewer",
                "GSD and git inspection route",
                active_area == "Reviewer",
                &[
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+Enter", "Cmd/Ctrl/Alt+R"],
                        action: "Open Reviewer from workspace",
                        area: "Workspace route",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl/Alt+R", "Esc"],
                        action: "Exit Reviewer",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["Left/Right", "Shift+Tab/Tab"],
                        action: "Move between reviewer columns",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["Up/Down"],
                        action: "Move selected reviewer row",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["F"],
                        action: "Toggle full-file and diff view",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["N", "Shift+N"],
                        action: "Jump between full-file blocks",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["C"],
                        action: "Copy selected reviewer prompt into Agent",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["Cmd/Ctrl+X", "Alt+X"],
                        action: "Open selected reviewer target in Helix",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["R"],
                        action: "Reload reviewer data",
                        area: "Reviewer route",
                    },
                    HelpShortcut {
                        keys: &["B"],
                        action: "Open branch switcher",
                        area: "Reviewer route",
                    },
                ],
                language,
            );
        });
}

/// Group shortcut rows under a plain heading. Example: the visible workspace scope gets a Current marker.
fn help_scope(
    ui: &mut Ui,
    title: &'static str,
    subtitle: &'static str,
    active: bool,
    shortcuts: &[HelpShortcut],
    language: AppLanguage,
) {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        typography(ui, TextKind::Strong, i18n::text(language, title));
        typography(ui, TextKind::Secondary, i18n::text(language, subtitle));
        if active {
            typography(ui, TextKind::Secondary, i18n::text(language, "Current"));
        }
    });
    for shortcut in shortcuts {
        help_shortcut_row(ui, *shortcut, language);
    }
}

/// Align the keys, action and context, stacking the latter on narrow windows. Example: Esc -> Close popups.
fn help_shortcut_row(ui: &mut Ui, shortcut: HelpShortcut, language: AppLanguage) {
    let width = ui.available_width();
    let keys_width = (width * 0.32).min(224.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(keys_width, 22.0),
            Layout::left_to_right(Align::Center).with_main_wrap(true),
            |ui| {
                ui.set_min_width(keys_width);
                for (index, key) in shortcut.keys.iter().enumerate() {
                    if index > 0 {
                        typography(ui, TextKind::Secondary, i18n::text(language, "or"));
                    }
                    key_chip(ui, key);
                }
            },
        );
        let action = i18n::text(language, shortcut.action);
        let area = i18n::text(language, shortcut.area);
        if width >= 560.0 {
            let action_width = ui.available_width() * 0.54;
            ui.allocate_ui_with_layout(
                Vec2::new(action_width, 22.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_min_width(action_width);
                    typography(ui, TextKind::Body, action);
                },
            );
            ui.vertical(|ui| typography(ui, TextKind::Secondary, area));
        } else {
            ui.vertical(|ui| {
                typography(ui, TextKind::Body, action);
                typography(ui, TextKind::Secondary, area);
            });
        }
    });
}

/// Draw a Help keycap. Example: "Esc" displays the dismissal key.
fn key_chip(ui: &mut Ui, text: &str) {
    typography(ui, TextKind::Keyboard, text);
}

fn current_help_area(
    workspace: Option<&WorkspaceViewData>,
    workspace_terminal_open: bool,
    reviewer_helix_open: bool,
    notifications_open: bool,
) -> &'static str {
    if notifications_open {
        return "Notifications";
    }
    let Some(workspace) = workspace else {
        return "Global";
    };
    if reviewer_helix_open || workspace_terminal_open {
        return "Terminal";
    }
    if workspace.route == Route::Reviewer {
        return "Reviewer";
    }
    match workspace.center_mode {
        CenterMode::Editor | CenterMode::Preview => "Markdown",
        CenterMode::Agent | CenterMode::Terminal => "Workspace",
    }
}

/// Draw a compact full-width settings or About section. Example: font preferences -> one card.
fn settings_card(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    egui_antd::card_with(
        ui,
        "",
        egui_antd::CardOptions {
            width: Some(ui.available_width()),
            small: true,
            ..Default::default()
        },
        content,
    );
}

/// Map the Ant Select index to a typed setting. Example: select Chinese -> AppLanguage::Chinese.
fn settings_select<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut T,
    choices: &[T],
    title: impl Fn(T) -> &'static str,
) -> bool {
    let options: Vec<_> = choices
        .iter()
        .map(|&choice| egui_antd::OptionItem {
            label: title(choice),
            enabled: true,
        })
        .collect();
    let mut selected = choices.iter().position(|choice| choice == value);
    let response = egui_antd::select_inline(
        ui,
        ui.make_persistent_id(id),
        label,
        &options,
        &mut selected,
        Default::default(),
        egui_antd::SelectPresentation {
            field_width: Some(180.0),
            ..Default::default()
        },
    );
    if response.changed()
        && let Some(index) = selected
    {
        *value = choices[index];
        return true;
    }
    false
}

/// Select an effort override, e.g. Default (xhigh) clears a Codex N override.
fn nmk_effort_select(ui: &mut Ui, label: &str, kind: AgentKind, value: &mut Option<String>, default: &'static str) {
    typography(ui, TextKind::Body, label);
    let levels: Vec<_> = std::iter::once(None).chain(kind.effort_levels().iter().copied().map(Some)).collect();
    let mut selected = levels.iter().copied().find(|level| *level == value.as_deref()).flatten();
    if settings_select(ui, label, default, &mut selected, &levels, |level| level.unwrap_or(default)) {
        *value = selected.map(str::to_owned);
    }
}

/// Edit a bounded setting at its stored precision. Example: 14 px + 0.25 -> 14.25 px.
fn settings_number<T: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    bounds: std::ops::RangeInclusive<T>,
    step: f64,
    suffix: &str,
) -> bool {
    let mut number = value.to_f64();
    let response = egui_antd::input_number_field(
        ui,
        label,
        &mut number,
        bounds.start().to_f64()..=bounds.end().to_f64(),
        egui_antd::InputNumberFieldOptions {
            number: egui_antd::InputNumberOptions {
                step,
                precision: Some(if T::INTEGRAL { 0 } else { 2 }),
                ..Default::default()
            },
            hide_label: true,
            suffix,
            ..Default::default()
        },
    );
    if response.changed() {
        *value = T::from_f64(number);
    }
    response.changed()
}

/// Align descriptions, values and editable controls on one grid. Example: Theme and Interface language share a value column.
fn settings_field<R>(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let label_width = (ui.available_width() * 0.38).min(188.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(label_width, 22.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_min_width(label_width);
                typography(ui, TextKind::Secondary, label);
            },
        );
        control(ui)
    })
    .inner
}

/// Show a read-only setting. Example: Theme -> Dark.
fn settings_row(ui: &mut Ui, label: &str, value: &str) {
    settings_field(ui, label, |ui| typography(ui, TextKind::Body, value));
}

/// Select the application locale. Example: 中文 -> immediately change the interface language.
fn language_settings_editor(ui: &mut Ui, language: &mut AppLanguage) -> bool {
    let label = i18n::text(*language, "Interface language");
    settings_field(ui, label, |ui| {
        settings_select(
            ui,
            "app-language",
            label,
            language,
            i18n::app_languages(),
            i18n::language_label,
        )
    })
}

/// Select the default agent. Example: Claude -> newly added workspaces use Claude.
fn default_agent_settings_editor(
    ui: &mut Ui,
    default_agent_kind: &mut AgentKind,
    language: AppLanguage,
) -> bool {
    let label = i18n::text(language, "New workspace agent");
    settings_field(ui, label, |ui| {
        settings_select(
            ui,
            "default-agent-kind",
            label,
            default_agent_kind,
            &AgentKind::all(),
            AgentKind::title,
        )
    })
}

/// Show the account or offer authorization. Example: clicking Auth -> open the authorization dialog.
fn codex_auth_settings_editor(
    ui: &mut Ui,
    state: &CodexAuthUiState,
    language: AppLanguage,
) -> bool {
    let start_auth = settings_field(ui, i18n::text(language, "Codex auth"), |ui| {
        if state.in_flight {
            typography(ui, TextKind::Warning, i18n::text(language, "Authorizing"));
        } else if let Some(info) = state.info.as_ref() {
            typography(ui, TextKind::Body, codex_auth_identity(info));
        } else {
            return secondary_action(ui, i18n::text(language, "Auth")).clicked();
        }
        false
    });
    if let Some(error) = &state.error {
        typography(ui, TextKind::Danger, error);
    }
    start_auth
}

/// 绘制 Codex 认证弹窗内容。
fn codex_auth_dialog_content(ui: &mut Ui, state: &CodexAuthUiState, language: AppLanguage) {
    typography(
        ui,
        TextKind::Strong,
        if state.in_flight {
            i18n::text(language, "Waiting for browser authorization")
        } else if state.info.is_some() {
            i18n::text(language, "Codex authorization complete")
        } else {
            i18n::text(language, "Codex authorization failed")
        },
    );
    ui.add_space(10.0);
    if let Some(info) = state.info.as_ref()
        && !state.in_flight
    {
        ui.horizontal(|ui| {
            typography(ui, TextKind::Secondary, i18n::text(language, "Account"));
            badge(ui, codex_auth_identity(info).as_str(), theme::success());
        });
        return;
    }
    if let Some(error) = state.error.as_ref()
        && !state.in_flight
    {
        typography(ui, TextKind::Danger, error);
        return;
    }
    if let Some(started_at) = state.started_at {
        typography(
            ui,
            TextKind::Secondary,
            format!(
                "{} {}s",
                i18n::text(language, "Elapsed"),
                started_at.elapsed().as_secs()
            ),
        );
    }
    if let Some(url) = state.auth_url.as_ref() {
        ui.add_space(8.0);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "Authorization URL"),
        );
        settings_card(ui, |ui| {
            typography(ui, TextKind::Code, url);
        });
    }
}

/// Returns the best Codex account label for settings.
fn codex_auth_identity(info: &crate::ai::CodexAuthInfo) -> String {
    info.email
        .clone()
        .unwrap_or_else(|| info.account_id.clone())
}

/// Draws the per-kind provider picker. Example: Claude `work.json` -> `work` option.
fn agent_model_provider_picker(
    ui: &mut Ui,
    language: AppLanguage,
    id: impl std::hash::Hash + std::fmt::Debug,
    kind: AgentKind,
    model_provider: &mut String,
    model_providers: &[String],
) -> egui::Response {
    let codex = kind == AgentKind::Codex;
    // Codex accepts any provider id from config.toml, so it keeps a free-form input.
    // Claude profiles must exist as files under ~/.gsdv/claudes, so it only offers choices.
    let input = codex.then(|| {
        let response = ui.add(
            egui_antd::Input::new(model_provider)
                .placeholder(i18n::text(language, "empty passes no -c model_provider"))
                .width(ui.available_width()),
        );
        ui.add_space(8.0);
        response
    });
    let openai = data::CODEX_MODEL_PROVIDER_OPENAI;
    let mut labels = vec![i18n::text(language, "None")];
    if codex {
        labels.push(openai);
    }
    labels.extend(
        model_providers
            .iter()
            .map(|name| name.trim())
            .filter(|name| !name.is_empty() && (!codex || *name != openai)),
    );
    let current = model_provider.trim();
    let mut selected = if current.is_empty() {
        0
    } else {
        labels[1..]
            .iter()
            .position(|label| *label == current)
            .map_or(usize::MAX, |index| index + 1)
    };
    let choices = ui
        .push_id(id, |ui| egui_antd::radio(ui, &labels, &mut selected))
        .inner;
    let mut response = input.unwrap_or_else(|| choices.clone());
    if choices.changed() {
        model_provider.clear();
        if selected > 0 {
            model_provider.push_str(labels[selected]);
        }
        response.mark_changed();
    }
    response
}

/// 绘制运行时设置，适用于重绘、Agent 与番茄钟行为。
fn runtime_settings_editor(
    ui: &mut Ui,
    settings: &mut RuntimeSettings,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        typography(ui, TextKind::Strong, i18n::text(language, "Rendering"));
        ui.add_space(4.0);
        settings_field(ui, i18n::text(language, "Max FPS"), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Max FPS"),
                    &mut settings.max_frame_rate,
                    data::MIN_MAX_FRAME_RATE..=data::MAX_MAX_FRAME_RATE,
                    1.0,
                    "",
                );
        });
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "Caps application-scheduled repaint requests."),
        );
        ui.add_space(4.0);
        typography(ui, TextKind::Strong, i18n::text(language, "Agent"));
        ui.add_space(4.0);
        settings_field(ui, i18n::text(language, "Auto go after idle minutes"), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Auto go after idle minutes"),
                    &mut settings.agent_busy_auto_go_minutes,
                    data::MIN_AGENT_BUSY_AUTO_GO_MINUTES..=data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
                    1.0,
                    "",
                );
        });
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Sends go once when a Busy agent has no new output.",
            ),
        );
        ui.add_space(6.0);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "Custom quick replies"),
        );
        changed |= ui
            .add(
                egui_antd::Input::new(&mut settings.agent_custom_quick_replies)
                    .placeholder(i18n::text(language, "one reply per line"))
                    .width(ui.available_width())
                    .multiline(4),
            )
            .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Shown as the second row in the Agent right-click menu.",
            ),
        );
        ui.add_space(6.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Auto translate Agent input after idle"),
            &mut settings.agent_input_translation_auto_trigger,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Runs Cmd/Alt+M after the Agent draft stops changing for about 500 ms.",
            ),
        );
        ui.add_space(6.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Allow Codex HTTP fallback after 5 WS failures"),
            &mut settings.codex_responses_http_fallback_enabled,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "When disabled, Codex Responses keeps rebuilding WebSocket connections instead of silently using HTTP.",
            ),
        );
        ui.add_space(4.0);
        typography(ui, TextKind::Strong, i18n::text(language, "Remote server"));
        ui.add_space(4.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Enable remote server"),
            &mut settings.remote_server_enabled,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Listens for the built-in remote HTTP and WebSocket API.",
            ),
        );
        ui.add_space(4.0);
        settings_field(ui, i18n::text(language, "Listen address"), |ui| {
                changed |= ui
                    .add(
                        egui_antd::Input::new(&mut settings.remote_server_host)
                            .width(220.0)
                            .placeholder(data::DEFAULT_REMOTE_SERVER_HOST),
                    )
                    .changed();
        });
        settings_field(ui, i18n::text(language, "Port"), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Port"),
                    &mut settings.remote_server_port,
                    data::MIN_REMOTE_SERVER_PORT..=data::MAX_REMOTE_SERVER_PORT,
                    1.0,
                    "",
                );
        });
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Changes restart the listener after Settings events are processed.",
            ),
        );
        ui.add_space(4.0);
        typography(ui, TextKind::Strong, i18n::text(language, "Pomodoro"));
        ui.add_space(4.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Enable pomodoro"),
            &mut settings.pomodoro_enabled,
        )
        .changed();
        ui.add_space(6.0);
        settings_field(ui, i18n::text(language, "Work minutes"), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Work minutes"),
                    &mut settings.pomodoro_work_minutes,
                    data::MIN_POMODORO_MINUTES..=data::MAX_POMODORO_MINUTES,
                    1.0,
                    "",
                );
        });
        settings_field(ui, i18n::text(language, "Rest minutes"), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Rest minutes"),
                    &mut settings.pomodoro_rest_minutes,
                    data::MIN_POMODORO_MINUTES..=data::MAX_POMODORO_MINUTES,
                    1.0,
                    "",
                );
        });
        settings_field(ui, i18n::text(language, "Warning remaining percent"), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Warning remaining percent"),
                    &mut settings.pomodoro_warning_remaining_percent,
                    data::MIN_POMODORO_WARNING_REMAINING_PERCENT
                        ..=data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
                    1.0,
                    "%",
                );
        });
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Rest shows a pixel cat; state resets when gsdv restarts.",
            ),
        );
    });
    settings.max_frame_rate = settings
        .max_frame_rate
        .clamp(data::MIN_MAX_FRAME_RATE, data::MAX_MAX_FRAME_RATE);
    settings.agent_busy_auto_go_minutes = settings.agent_busy_auto_go_minutes.clamp(
        data::MIN_AGENT_BUSY_AUTO_GO_MINUTES,
        data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
    );
    settings.pomodoro_work_minutes = settings
        .pomodoro_work_minutes
        .clamp(data::MIN_POMODORO_MINUTES, data::MAX_POMODORO_MINUTES);
    settings.pomodoro_rest_minutes = settings
        .pomodoro_rest_minutes
        .clamp(data::MIN_POMODORO_MINUTES, data::MAX_POMODORO_MINUTES);
    settings.pomodoro_warning_remaining_percent =
        settings.pomodoro_warning_remaining_percent.clamp(
            data::MIN_POMODORO_WARNING_REMAINING_PERCENT,
            data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
        );
    settings.remote_server_host = settings.remote_server_host.trim().to_string();
    if settings.remote_server_host.is_empty() {
        settings.remote_server_host = data::DEFAULT_REMOTE_SERVER_HOST.to_string();
    }
    settings.remote_server_port = settings
        .remote_server_port
        .clamp(data::MIN_REMOTE_SERVER_PORT, data::MAX_REMOTE_SERVER_PORT);
    changed
}

/// 绘制网络代理设置，适用于所有新启动的终端后端进程。
fn network_settings_editor(
    ui: &mut Ui,
    settings: &mut NetworkSettings,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        typography(ui, TextKind::Strong, i18n::text(language, "Network proxy"));
        ui.add_space(4.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Enable proxy"),
            &mut settings.proxy_enabled,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Disable this switch to keep proxy values saved without injecting them.",
            ),
        );
        ui.add_space(4.0);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "HTTP / HTTPS / SOCKS proxy"),
        );
        changed |= ui
            .add(
                egui_antd::Input::new(&mut settings.proxy)
                    .width(ui.available_width())
                    .placeholder("http://127.0.0.1:7890 or socks5://127.0.0.1:7891"),
            )
            .changed();
        if !settings.proxy_enabled {
            typography(
                ui,
                TextKind::Secondary,
                i18n::text(
                    language,
                    "Proxy is disabled; proxy and no_proxy values are saved but not injected.",
                ),
            );
        }
        ui.add_space(4.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Generate paired HTTP/SOCKS env vars"),
            &mut settings.mirror_proxy_protocol,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "When enabled, http:// also sets all_proxy=socks5://..., and socks5:// also sets http_proxy/https_proxy=http://....",
            ),
        );
        ui.add_space(4.0);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "Additional no_proxy entries"),
        );
        changed |= ui
            .add(
                egui_antd::Input::new(&mut settings.no_proxy)
                    .width(ui.available_width())
                    .placeholder("example.com,.internal,10.0.0.0/8"),
            )
            .changed();
        ui.add_space(4.0);
        typography(
            ui,
            TextKind::Secondary,
            format!(
                "{}: {}",
                i18n::text(language, "Built in, always included"),
                data::BUILTIN_NO_PROXY.join(", ")
            ),
        );
        typography(
            ui,
            TextKind::Secondary,
            format!(
                "{}: {}",
                i18n::text(language, "Effective no_proxy"),
                settings.effective_no_proxy()
            ),
        );
    });
    changed
}

fn font_settings_editor(
    ui: &mut Ui,
    settings: &mut FontSettings,
    system_fonts: &[SystemFontEntry],
    default_filter: &mut FontPickerFilter,
    default_fallback_filter: &mut FontPickerFilter,
    agent_filter: &mut FontPickerFilter,
    agent_fallback_filter: &mut FontPickerFilter,
    terminal_filter: &mut FontPickerFilter,
    terminal_fallback_filter: &mut FontPickerFilter,
    editor_filter: &mut FontPickerFilter,
    editor_fallback_filter: &mut FontPickerFilter,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        typography(ui, TextKind::Strong, i18n::text(language, "Fonts"));
        ui.add_space(4.0);
        changed |= font_surface_settings_editor(
            ui,
            i18n::text(language, "Default fonts"),
            &mut settings.default_fonts,
            system_fonts,
            default_filter,
            default_fallback_filter,
            false,
            language,
        );
        ui.add_space(4.0);
        changed |= font_surface_settings_editor(
            ui,
            i18n::text(language, "Agent"),
            &mut settings.agent,
            system_fonts,
            agent_filter,
            agent_fallback_filter,
            true,
            language,
        );
        ui.add_space(4.0);
        changed |= font_surface_settings_editor(
            ui,
            i18n::text(language, "Terminal"),
            &mut settings.terminal,
            system_fonts,
            terminal_filter,
            terminal_fallback_filter,
            true,
            language,
        );
        ui.add_space(4.0);
        changed |= font_surface_settings_editor(
            ui,
            i18n::text(language, "Markdown editor"),
            &mut settings.editor,
            system_fonts,
            editor_filter,
            editor_fallback_filter,
            true,
            language,
        );
    });
    changed
}

fn font_surface_settings_editor(
    ui: &mut Ui,
    label: &str,
    settings: &mut data::FontSurfaceSettings,
    system_fonts: &[SystemFontEntry],
    filter: &mut FontPickerFilter,
    fallback_filter: &mut FontPickerFilter,
    allow_default: bool,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    if !allow_default && settings.family == data::FontFamilySetting::Default {
        settings.family = data::FontFamilySetting::Monospace;
        changed = true;
    }
    ui.vertical(|ui| {
        typography(ui, TextKind::Secondary, label);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "Primary font"),
        );
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Font size"),
                    &mut settings.size,
                    9.0..=28.0,
                    0.25,
                    " px",
                );
                let combo_width = ui.available_width().max(120.0);
                changed |= primary_font_picker(
                    ui,
                    label,
                    settings,
                    system_fonts,
                    filter,
                    allow_default,
                    combo_width,
                    language,
                );
            });
        });
        if settings.family == data::FontFamilySetting::Default {
            settings.system_name = None;
            settings.system_path = None;
            settings.fallback_system_name = None;
            settings.fallback_system_path = None;
        } else {
            ui.add_space(4.0);
            typography(
                ui,
                TextKind::Secondary,
                i18n::text(language, "Fallback font"),
            );
            changed |=
                fallback_font_picker(ui, label, settings, system_fonts, fallback_filter, language);
        }
    });
    settings.size = settings.size.clamp(9.0, 28.0);
    changed
}

/// Renders each supported family before the filtered system fonts. Example: select Default -> reset overrides.
fn primary_font_picker(
    ui: &mut Ui,
    label: &str,
    settings: &mut data::FontSurfaceSettings,
    system_fonts: &[SystemFontEntry],
    filter: &mut FontPickerFilter,
    allow_default: bool,
    width: f32,
    language: AppLanguage,
) -> bool {
    font_picker_popup(
        ui,
        (label, "primary-font"),
        &font_surface_label(settings),
        width,
        |ui| {
            font_filter_search_box(ui, filter, i18n::text(language, "filter fonts"));
            for family in [
                data::FontFamilySetting::Default,
                data::FontFamilySetting::Monospace,
                data::FontFamilySetting::Proportional,
            ] {
                if family == data::FontFamilySetting::Default && !allow_default {
                    continue;
                }
                let active = settings.family == family;
                if egui_antd::menu_option(
                    ui,
                    active,
                    i18n::text(language, font_family_setting_label(family)),
                )
                .clicked()
                {
                    settings.family = family;
                    if family == data::FontFamilySetting::Default {
                        settings.system_name = None;
                        settings.system_path = None;
                        settings.fallback_system_name = None;
                        settings.fallback_system_path = None;
                    }
                    filter.clear();
                    ui.close();
                    return !active;
                }
            }
            let selected_path = (settings.family == data::FontFamilySetting::System)
                .then_some(settings.system_path.as_deref())
                .flatten();
            if let Some(font) = matching_font_rows(
                ui,
                system_fonts,
                &filter.normalized,
                selected_path,
                language,
            ) {
                settings.family = data::FontFamilySetting::System;
                settings.system_name = Some(font.name.clone());
                settings.system_path = Some(font.path.to_string_lossy().into_owned());
                filter.clear();
                ui.close();
                return true;
            }
            false
        },
    )
}

/// Render the selected primary or fallback font and build its list only while open. Example: click Mono -> picker.
fn font_picker_popup(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    current: &str,
    width: f32,
    content: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let trigger = ui
        .push_id(id, |ui| {
            let mut button = egui_antd::Button::new(current).block(true);
            if let Some(down) =
                egui_antd::OfficialIcon::find("down", egui_antd::IconStyle::Outlined)
            {
                button = button.icon(down, egui_antd::IconPlacement::End);
            }
            ui.add_sized(
                [
                    width,
                    egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Middle),
                ],
                button,
            )
        })
        .inner;
    egui_antd::popover_on(
        ui,
        &trigger,
        egui_antd::PopupOptions {
            trigger: egui_antd::PopupTrigger::Click,
            placement: egui::RectAlign::BOTTOM_START,
            arrow: false,
        },
        |ui| {
            ui.set_width((width - 24.0).max(120.0));
            content(ui)
        },
    )
    .unwrap_or(false)
}

/// Focus the popup search and prepare its fuzzy-match key. Example: " MONO " -> "mono".
fn font_filter_search_box(ui: &mut Ui, filter: &mut FontPickerFilter, hint: &str) {
    let response = ui.add(
        egui_antd::Input::new(&mut filter.text)
            .width(ui.available_width())
            .placeholder(hint),
    );
    uiloop::egui::keep_focus(&response);
    if response.changed() {
        filter.sync_normalized();
    }
}

/// Virtualize matching system fonts, keeping name and path matching. Example: choose a visible face -> its entry.
fn matching_font_rows<'a>(
    ui: &mut Ui,
    fonts: &'a [SystemFontEntry],
    query: &str,
    selected_path: Option<&str>,
    language: AppLanguage,
) -> Option<&'a SystemFontEntry> {
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(language, "System fonts"),
    );
    // An empty search uses the original slice directly even for large installed catalogs.
    let matches = (!query.is_empty()).then(|| {
        fonts
            .iter()
            .filter(|font| font_matches_filter_key(font, query))
            .collect::<Vec<_>>()
    });
    let len = matches.as_ref().map_or(fonts.len(), Vec::len);
    if len == 0 {
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "No matching system fonts"),
        );
        return None;
    }
    let row_height = egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Middle);
    let mut selected = None;
    egui_antd::AntScrollArea::vertical()
        .max_height(220.0)
        .show_rows(ui, row_height, len, |ui, rows| {
            for index in rows {
                let font = matches
                    .as_ref()
                    .map_or_else(|| &fonts[index], |matches| matches[index]);
                if egui_antd::menu_option(
                    ui,
                    selected_path.is_some_and(|path| Path::new(path) == font.path),
                    &font.name,
                )
                .clicked()
                {
                    selected = Some(font);
                }
            }
        });
    selected
}

/// Render optional fallback selection. Example: Automatic -> clear the explicit fallback font.
fn fallback_font_picker(
    ui: &mut Ui,
    label: &str,
    settings: &mut data::FontSurfaceSettings,
    system_fonts: &[SystemFontEntry],
    filter: &mut FontPickerFilter,
    language: AppLanguage,
) -> bool {
    font_picker_popup(
        ui,
        (label, "fallback-font"),
        &fallback_font_surface_label(settings),
        ui.available_width().max(120.0),
        |ui| {
            font_filter_search_box(ui, filter, i18n::text(language, "filter fallback fonts"));
            if egui_antd::menu_option(
                ui,
                settings.fallback_system_path.is_none(),
                i18n::text(language, "Automatic"),
            )
            .clicked()
            {
                let changed = settings.fallback_system_name.is_some()
                    || settings.fallback_system_path.is_some();
                settings.fallback_system_name = None;
                settings.fallback_system_path = None;
                filter.clear();
                ui.close();
                return changed;
            }
            if let Some(font) = matching_font_rows(
                ui,
                system_fonts,
                &filter.normalized,
                settings.fallback_system_path.as_deref(),
                language,
            ) {
                settings.fallback_system_name = Some(font.name.clone());
                settings.fallback_system_path = Some(font.path.to_string_lossy().into_owned());
                filter.clear();
                ui.close();
                return true;
            }
            false
        },
    )
}

fn font_family_setting_label(family: data::FontFamilySetting) -> &'static str {
    match family {
        data::FontFamilySetting::Default => "Use default",
        data::FontFamilySetting::Monospace => "Monospace",
        data::FontFamilySetting::Proportional => "Proportional",
        data::FontFamilySetting::System => "System",
    }
}

fn fallback_font_surface_label(settings: &data::FontSurfaceSettings) -> String {
    settings
        .fallback_system_name
        .clone()
        .unwrap_or_else(|| "Automatic".to_string())
}

/// Chooses the initial directory for the agent work-dir picker.
fn work_dir_dialog_start_dir(input: &str, workspace_path: Option<&Path>) -> Option<PathBuf> {
    let input = input.trim();
    if !input.is_empty() {
        let path = PathBuf::from(input);
        if path.is_dir() {
            return Some(path);
        }
    }
    workspace_path.map(Path::to_path_buf)
}

fn font_surface_label(settings: &data::FontSurfaceSettings) -> String {
    match settings.family {
        data::FontFamilySetting::System => settings
            .system_name
            .clone()
            .unwrap_or_else(|| "System font".to_string()),
        family => font_family_setting_label(family).to_string(),
    }
}

fn about_dialog_content(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
    settings_card(ui, |ui| {
        ui.horizontal_top(|ui| {
            pill_icon(ui, "g", theme::primary());
            ui.vertical(|ui| {
                typography(ui, TextKind::Title, APP_NAME);
                typography(ui, TextKind::Secondary, format!("Version {APP_VERSION}"));
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                badge(ui, "egui desktop", theme::primary());
            });
        });
    });

    ui.add_space(2.0);
    typography(ui, TextKind::Body, APP_DESCRIPTION);
    ui.add_space(6.0);

    egui_antd::AntScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            about_row(
                ui,
                "Workspace",
                "Rail, outline tree, Markdown editor, rendered preview, embedded Agent, and workspace terminal.",
            );
            about_row(
                ui,
                "Reviewer",
                "GSD and git review surfaces for provenance, diffs, branch switching, and repo scripts.",
            );
            about_row(
                ui,
                "Runtime",
                "Single-process eframe app with direct alacritty_terminal embedded child processes.",
            );
            let graphics = format!(
                "wgpu · {}",
                crate::gui::gpu::selected_adapter().unwrap_or("adapter not selected yet")
            );
            about_row(ui, "Graphics", &graphics);
            about_row(
                ui,
                "Storage",
                "Workspace metadata and UI state are persisted under ~/.gsdv/store.",
            );
            about_row(
                ui,
                "Design",
                "Light desktop workspace, dense navigation, shallow borders, and keyboard-first routing.",
            );
            ui.add_space(8.0);
            typography(ui, TextKind::Secondary, APP_COPYRIGHT);
        });
}

fn about_row(ui: &mut Ui, label: &str, value: &str) {
    settings_card(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(104.0, 44.0),
                Layout::top_down(Align::Min),
                |ui| {
                    typography(ui, TextKind::Strong, label);
                },
            );
            typography(ui, TextKind::Secondary, value);
        });
    });
    ui.add_space(8.0);
}

#[cfg(test)]
#[path = "font_picker_e2e_test.rs"]
mod font_picker_e2e_test;
