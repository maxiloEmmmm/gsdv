//! 应用级弹窗和设置页业务。
//!
//! 这个模块是 `app.rs` 的子模块，专门承接 modal、settings、help、about
//! 等界面业务；主 app 文件只负责状态拥有、事件调度和顶层渲染编排。

use super::*;
use egui_antd::{TextKind, typography};
pub(super) use gsdv_core::workspace::model::dialog::{DialogAction, DialogCommand};

impl GsdvGuiApp {
    /// 读取当前工作区的主弹窗，例如 Help -> Some(Help)。
    pub(super) fn active_app_dialog(&self) -> Option<AppDialog> {
        match self.ctl.layer(LayerKind::App)? {
            AppLayer::App(dialog) => Some(dialog.clone()),
            _ => None,
        }
    }

    /// 读取工作流二级弹窗，例如未保存切换 -> 确认框。
    pub(super) fn active_workflow_quick_overlay_dialog(&self) -> Option<AppDialog> {
        match self.ctl.layer(LayerKind::Quick)? {
            AppLayer::Quick(dialog) => Some(dialog.clone()),
            _ => None,
        }
    }

    /// 绘制已打开的主弹窗，例如 Help -> 快捷键列表。
    pub(super) fn app_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.active_app_dialog() else {
            return;
        };
        let Some(id) = self.ctl.layer_id(LayerKind::App) else {
            return;
        };
        let mut next_dialog = Some(dialog.clone());
        let mut command = None;
        let screen = ctx.content_rect();

        let modal = self.ant_modal(id);
        let title = app_dialog_title(&dialog, self.ctl.app_language);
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
            AppDialog::NmkWorkspaceModels { .. } => Vec2::new(750.0, 490.0),
            AppDialog::AgentExitedAbnormally { .. } => Vec2::new(620.0, 340.0),
            AppDialog::Help => Vec2::new(760.0, 640.0),
            AppDialog::Settings => Vec2::new(620.0, 600.0),
            AppDialog::About => Vec2::new(560.0, 460.0),
            _ => Vec2::new(440.0, 250.0),
        };
        modal.show(ctx, title, size, app_overlay::AppModal::actions_only(), |ui| match dialog.clone() {
                AppDialog::NmkWorkspaceModels { path, mut models, mut defaults, mut column_text } => {
                    let language = self.ctl.app_language;
                    if let Some(ws) = self.ctl.current_workspace() {
                        let provider = self.ctl.workspace.nmk_workspace_provider(ws, AgentKind::Codex);
                        nmk_model_table(ui, language, &mut models, defaults.agent.unwrap_or(ws.agent_kind), &mut column_text);
                        nmk_global_defaults(ui, language, &mut defaults, ws.agent_kind, provider.as_deref());
                    }
                    typography(ui, TextKind::Secondary, i18n::text(language, "Changes to project overrides restart this project’s NMK sessions."));
                    let mut save = false;
                    let mut cancel = false;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        save = primary_action(ui, i18n::text(language, "Save")).clicked();
                        cancel = secondary_action(ui, i18n::text(language, "Cancel")).clicked();
                    });
                    next_dialog = if save {
                        command = Some(DialogCommand::NmkWorkspaceModels(path, models, defaults));
                        None
                    } else if cancel {
                        None
                    } else {
                        Some(AppDialog::NmkWorkspaceModels { path, models, defaults, column_text })
                    };
                }
                AppDialog::NmkAgentSetting { path, id, field, mut value } => {
                    use app_nmk_terminal::NmkField;
                    let language = self.ctl.app_language;
                    let mut save = None;
                    if field == NmkField::Restart {
                        typography(ui, TextKind::Body, i18n::text(language, "Resume keeps the stored session id. New clears the stored session and starts fresh."));
                    } else {
                        let input = ui.add(egui_antd::Input::new(&mut value).width(ui.available_width()));
                        if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            save = Some(false);
                        }
                        if field == NmkField::HelixDir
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
                        .ctl.current_workspace()
                        .and_then(|workspace| workspace.selected_file.clone());
                    let workspace_favorites = self
                        .ctl.current_workspace()
                        .map(|workspace| workspace.outline_favorites.clone())
                        .unwrap_or_default();
                    recent_markdown_outline_dialog_content(
                        ui,
                        &mut nodes,
                        selected.as_deref(),
                        &workspace_favorites,
                        &self.global_outline_favorites,
                        &mut action,
                        self.ctl.app_language,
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
                        .ctl.current_workspace()
                        .map(|workspace| workspace.path.clone())
                        .unwrap_or_default();
                    let targets = self.ctl
                        .workspace.slots
                        .get(self.ctl.active_workspace()).map(|slot| &slot.helix_recent)
                        .cloned()
                        .unwrap_or_default();
                    if targets.is_empty() {
                        ui.centered_and_justified(|ui| {
                            typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "No recent Helix targets"));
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
                                    self.ctl.app_language,
                                    "You have unsaved changes",
                                ));
                            typography(ui, TextKind::Secondary, i18n::text(
                                self.ctl.app_language,
                                "Save before switching files, discard edits, or stay on the current file.",
                            ));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Discard")).clicked()
                        {
                            command = Some(DialogCommand::DiscardThenOpen(target.clone()));
                            next_dialog = None;
                        }
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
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
                                    self.ctl.app_language,
                                    "You have unsaved workflow changes",
                                ));
                            typography(ui, TextKind::Secondary, i18n::text(
                                self.ctl.app_language,
                                "Save both panes before switching, discard edits, or stay here.",
                            ));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Discard")).clicked()
                        {
                            command = Some(DialogCommand::DiscardWorkflowThenSelect(target.clone(), open_mode));
                            next_dialog = None;
                        }
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
                            command = Some(DialogCommand::SaveWorkflowThenSelect(target.clone(), open_mode));
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::WorkflowAddProject {
                    spec_path,
                    mut key,
                } => {
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "New workflow project"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "KEY"));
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
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Create")),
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "New workflow task"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "PROJECT"));
                    typography(ui, TextKind::Body, &project_key);
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "KEY"));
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
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Create")),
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "New workflow step"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "TITLE"));
                    let key_response = ui.add(
                        egui_antd::Input::new(&mut key)
                            .placeholder("Step title")
                            .width(f32::INFINITY),
                    );
                    keep_focus(&key_response);
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "DESC"));
                    ui.add(egui_antd::Input::new(&mut desc).multiline(6).textarea_height(140.0).width(f32::INFINITY));
                    let request = WorkflowMutationRequest::AddStep {
                        task_path: task_path.clone(),
                        key: key.clone(),
                        desc: desc.clone(),
                    };
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_create,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Create")),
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Rename workflow project"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "CURRENT"));
                    typography(ui, TextKind::Body, display_path(&project_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "KEY"));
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
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Save")),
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Rename workflow task"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "KEY"));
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
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Save")),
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Rename workflow step"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "KEY"));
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
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Save")),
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Merge workflow steps"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "TASK"));
                    typography(ui, TextKind::Body, display_path(&task_path));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "TITLE"));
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
                    let error = self.ctl.workflow_mutation_key_error(&request);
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
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if ui
                            .add_enabled(
                                can_merge,
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Merge")),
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
                                    self.ctl.app_language,
                                    "Delete workflow item?",
                                ));
                            typography(ui, TextKind::Secondary, &workflow_delete_target_label(&target));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Delete")).clicked() {
                            command = Some(DialogCommand::MutateWorkflow(workflow_delete_target_request(&target)));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CreateMarkdown { dir, mut name } => {
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Create New Markdown File"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Name"));
                    let response = ui.add(egui_antd::Input::new(&mut name).width(f32::INFINITY));
                    keep_focus(&response);
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Common"));
                        for suggestion in MARKDOWN_NAME_SUGGESTIONS {
                            if markdown_name_suggestion_button(ui, suggestion).clicked() {
                                name = (*suggestion).to_string();
                                response.request_focus();
                            }
                        }
                    });
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Location"));
                    typography(ui, TextKind::Body, display_path(&dir));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Create")).clicked() {
                            command = Some(DialogCommand::CreateMarkdown(dir.clone(), name.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if next_dialog.is_some() {
                        next_dialog = Some(AppDialog::CreateMarkdown { dir, name });
                    }
                }
                AppDialog::CreateFolder { dir, mut name } => {
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Create New Folder"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Name"));
                    let response = ui.add(egui_antd::Input::new(&mut name).width(f32::INFINITY));
                    keep_focus(&response);
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Location"));
                    typography(ui, TextKind::Body, display_path(&dir));
                    let enter_create =
                        response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let mut create_requested = enter_create;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Create")).clicked() {
                            create_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Rename"));
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "New name"));
                    ui.add(egui_antd::Input::new(&mut name).width(f32::INFINITY));
                    ui.add_space(10.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Current path"));
                    typography(ui, TextKind::Body, display_path(&path));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Rename")).clicked() {
                            command = Some(DialogCommand::RenamePath(path.clone(), name.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                                    self.ctl.app_language,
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
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Delete")).clicked() {
                            command = Some(DialogCommand::DeletePath(path.clone(), is_dir));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CloseWorkspace { index } => {
                    let workspace = self.ctl.workspace.slots.get(index).map(|slot| &slot.data);
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.ctl.app_language,
                                    "Close workspace?",
                                ));
                            if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                                typography(ui, TextKind::Secondary, &display_path(&workspace.path));
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.ctl.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text(
                            self.ctl.app_language,
                            "This removes the workspace from gsdv and deletes its workspace memo file under ~/.gsdv/workspaces/<workspace-hash>/memo.md. The project directory itself is not deleted.",
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(
                                ui,
                                i18n::text(self.ctl.app_language, "Close Workspace"),
                            )
                            .clicked()
                        {
                            command = Some(DialogCommand::CloseWorkspace(index));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CloseAgentColumn { index, column_id } => {
                    let workspace = self.ctl.workspace.slots.get(index).map(|slot| &slot.data);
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
                                    self.ctl.app_language,
                                    "Close Agent column?",
                                ));
                            if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.ctl.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text_with_arg(
                            self.ctl.app_language,
                            "This closes the column and deletes {count} agent(s) in it.",
                            "{count}",
                            agent_count.to_string(),
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(ui, i18n::text(self.ctl.app_language, "Close Column"))
                                .clicked()
                        {
                            command = Some(DialogCommand::CloseAgentColumn(index, column_id.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::CloseAgentSubagent { index, id } => {
                    let workspace = self.ctl.workspace.slots.get(index).map(|slot| &slot.data);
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
                                    self.ctl.app_language,
                                    "Close subagent?",
                                ));
                            if let Some(name) = subagent_name {
                                typography(ui, TextKind::Secondary, name);
                            } else if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.ctl.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text(
                            self.ctl.app_language,
                            "This closes the subagent and deletes its session state.",
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if subagent_name.is_some()
                            && primary_action(ui, i18n::text(self.ctl.app_language, "Close Subagent"))
                                .clicked()
                        {
                            command = Some(DialogCommand::CloseAgent(index, id.clone()));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::RenameSubagent {
                    index,
                    id,
                    mut name,
                } => {
                    let workspace = self.ctl.workspace.slots.get(index).map(|slot| &slot.data);
                    let subagent_exists = workspace.is_some_and(|workspace| {
                        workspace
                            .subagents
                            .iter()
                            .any(|subagent| subagent.id == id)
                    });
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Rename subagent"));
                    if let Some(workspace) = workspace {
                        typography(ui, TextKind::Secondary, &workspace.name);
                    }
                    ui.add_space(12.0);
                    let response = ui.add(
                        egui_antd::Input::new(&mut name)
                            .placeholder(i18n::text(self.ctl.app_language, "subagent name"))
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
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Rename")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                    if save_requested && subagent_exists && !name.trim().is_empty() {
                        command = Some(DialogCommand::RenameAgent(index, id, name));
                        next_dialog = None;
                    }
                }
                AppDialog::CloseAgentRow { index, row_index } => {
                    let workspace = self.ctl.workspace.slots.get(index).map(|slot| &slot.data);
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
                            typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Close Agent row?"));
                            if let Some(workspace) = workspace {
                                typography(ui, TextKind::Secondary, &workspace.name);
                            } else {
                                typography(ui, TextKind::Secondary, i18n::text(
                                    self.ctl.app_language,
                                    "This workspace no longer exists.",
                                ));
                            }
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Warning, i18n::text_with_arg(
                            self.ctl.app_language,
                            "This closes the row and deletes {count} agent(s) in it.",
                            "{count}",
                            agent_count.to_string(),
                        ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(ui, i18n::text(self.ctl.app_language, "Close Row"))
                                .clicked()
                        {
                            command = Some(DialogCommand::CloseAgentRow(index, row_index));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                    let workspace = self.ctl.workspace.slots.get(index).map(|slot| &slot.data);
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "New subagent"));
                    if let Some(workspace) = workspace {
                        typography(ui, TextKind::Secondary, &workspace.name);
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "NAME"));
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
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "AGENT TYPE"));
                    let kinds = AgentKind::all();
                    let labels = kinds.map(|kind| kind.title());
                    let previous_agent_kind = agent_kind;
                    if let Some(choice) = dialog_choice(
                        ui,
                        ("add-subagent-agent-kind", index),
                        i18n::text(self.ctl.app_language, "AGENT TYPE"),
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
                        self.ctl.app_language,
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
                            self.ctl.app_language,
                            "MODEL PROVIDER (OPTIONAL)",
                        ));
                        let provider_before = agent_model_provider.clone();
                        agent_model_provider_picker(
                            ui,
                            self.ctl.app_language,
                            ("add-subagent-model-provider", index),
                            agent_kind,
                            &mut agent_model_provider,
                            if agent_kind == AgentKind::Claude {
                                &self.ctl.claude_provider_names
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
                        self.ctl.app_language,
                        "EFFORT (OPTIONAL)",
                    ));
                    let default_effort = i18n::text(self.ctl.app_language, "Default effort");
                    let levels = agent_kind.effort_levels();
                    let labels: Vec<_> = std::iter::once(default_effort)
                        .chain(levels.iter().copied())
                        .collect();
                    if let Some(choice) = dialog_choice(
                        ui,
                        ("add-subagent-agent-effort", index),
                        i18n::text(self.ctl.app_language, "EFFORT (OPTIONAL)"),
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
                            self.ctl.app_language,
                            "FAST MODE (OPTIONAL)",
                        ));
                        let labels = [i18n::text(self.ctl.app_language, "Default fast mode"), "On", "Off"];
                        let values = [None, Some(true), Some(false)];
                        let current = match agent_fast_mode {
                            None => labels[0],
                            Some(true) => labels[1],
                            Some(false) => labels[2],
                        };
                        if let Some(choice) = dialog_choice(
                            ui,
                            ("add-subagent-agent-fast-mode", index),
                            i18n::text(self.ctl.app_language, "FAST MODE (OPTIONAL)"),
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
                        self.ctl.app_language,
                        "WORK-DIR (OPTIONAL)",
                    ));
                    let work_dir_response = ui.add(
                        egui_antd::Input::new(&mut agent_work_dir)
                            .placeholder(i18n::text(self.ctl.app_language, "empty uses workspace root"))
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
                        self.ctl.app_language,
                        "CODE WORK-DIR (OPTIONAL)",
                    ));
                    let helix_work_dir_response = ui.add(
                        egui_antd::Input::new(&mut helix_work_dir)
                            .placeholder(i18n::text(self.ctl.app_language, "extra path lookup for Code"))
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
                        self.ctl.app_language,
                        "SESSION ID (OPTIONAL)",
                    ));
                    let session_response = ui.add(
                        egui_antd::Input::new(&mut session_id)
                            .placeholder(i18n::text(self.ctl.app_language, "resume an existing session"))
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
                                egui_antd::Button::primary(i18n::text(self.ctl.app_language, "Create")),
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
                    let workspace = self.ctl.agent_metadata_for_slot(index, &slot);
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Restart agent?"));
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
                        self.ctl.app_language,
                        "Resume keeps the stored session id. New clears the stored session and starts fresh.",
                    ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                        if workspace.is_some()
                            && secondary_action(
                                ui,
                                i18n::text(self.ctl.app_language, "Restart New"),
                            )
                            .clicked()
                        {
                            command = Some(DialogCommand::RestartAgent(index, slot.clone(), false));
                            next_dialog = None;
                        }
                        if workspace.is_some()
                            && primary_action(
                                ui,
                                i18n::text(self.ctl.app_language, "Restart Resume"),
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
                    let workspace = self.ctl.agent_metadata_for_slot(index, &slot);
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::danger());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Switch agent?"));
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
                                self.ctl.app_language,
                                "Switching agent type clears this workspace's stored session id and starts a new session.",
                            ));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workspace.is_some()
                            && primary_action(ui, i18n::text(self.ctl.app_language, "Switch")).clicked()
                        {
                            command = Some(DialogCommand::SwitchAgent(index, slot.clone(), next_kind));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::SetAgentModel {
                    index,
                    slot,
                    mut model,
                } => {
                    let workspace = self.ctl.agent_metadata_for_slot(index, &slot);
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Agent model"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.ctl.app_language,
                        "MODEL (OPTIONAL)",
                    ));
                    let response = ui.add(
                        egui_antd::Input::new(&mut model)
                            .placeholder(i18n::text(
                                self.ctl.app_language,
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
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                    let workspace = self.ctl.agent_metadata_for_slot(index, &slot);
                    let kind = workspace.as_ref().map_or(AgentKind::Codex, |item| item.agent_kind);
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Agent model provider"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.ctl.app_language,
                        "MODEL PROVIDER (OPTIONAL)",
                    ));
                    let provider_before = model_provider.clone();
                    let response = agent_model_provider_picker(
                        ui,
                        self.ctl.app_language,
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
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                    let workspace = self.ctl.agent_metadata_for_slot(index, &slot);
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Agent work-dir"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.ctl.app_language,
                        "WORK-DIR (OPTIONAL)",
                    ));
                    let mut picked_work_dir = None;
                    let response = ui
                        .horizontal(|ui| {
                            let response = ui.add(
                                egui_antd::Input::new(&mut work_dir)
                                    .placeholder(i18n::text(
                                        self.ctl.app_language,
                                        "empty uses workspace root",
                                    ))
                                    .width((ui.available_width() - 96.0).max(160.0)),
                            );
                            if secondary_action(ui, i18n::text(self.ctl.app_language, "Choose..."))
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
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                    let workspace = self.ctl.agent_metadata_for_slot(index, &slot);
                    typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Code work-dir"));
                    if let Some(workspace) = workspace.as_ref() {
                        typography(ui, TextKind::Secondary, &format!(
                            "{} · {}",
                            workspace.agent_kind.title(),
                            workspace.name
                        ));
                    }
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.ctl.app_language,
                        "CODE WORK-DIR (OPTIONAL)",
                    ));
                    let mut picked_work_dir = None;
                    let response = ui
                        .horizontal(|ui| {
                            let response = ui.add(
                                egui_antd::Input::new(&mut work_dir)
                                    .placeholder(i18n::text(
                                        self.ctl.app_language,
                                        "extra path lookup for Code",
                                    ))
                                    .width((ui.available_width() - 96.0).max(160.0)),
                            );
                            if secondary_action(ui, i18n::text(self.ctl.app_language, "Choose..."))
                                .clicked()
                            {
                                let start_dir = work_dir_dialog_start_dir(
                                    &work_dir,
                                    workspace.as_ref().map(|workspace| workspace.path.as_path()),
                                );
                                let mut dialog = rfd::FileDialog::new().set_title(i18n::text(
                                    self.ctl.app_language,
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
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
                            save_requested = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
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
                            typography(ui, TextKind::Strong, i18n::text(self.ctl.app_language, "Switch theme?"));
                            typography(ui, TextKind::Secondary, &i18n::text_with_arg(
                                self.ctl.app_language,
                                "The active agent will gracefully exit, then resume so it can reload terminal colors for {mode} mode.",
                                "{mode}",
                                theme_mode_label(next_mode),
                            ));
                        });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Switch")).clicked() {
                            command = Some(DialogCommand::ConfirmThemeSwitch(next_mode));
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::AgentExitedAbnormally { exit } => {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                            typography(ui, TextKind::Strong, i18n::text(
                                    self.ctl.app_language,
                                    "Agent exited abnormally",
                                ));
                            typography(ui, TextKind::Secondary, &i18n::text_with_arg(
                                self.ctl.app_language,
                                "The embedded agent process ended with {status}. You can try the same command outside gsdv to inspect the failure.",
                                "{status}",
                                &exit.status,
                            ));
                        });
                    });
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(self.ctl.app_language, "Command"));
                    egui_antd::typography_block(ui, egui_antd::TypographyBlock::Preformatted, &exit.command);
                    ui.add_space(12.0);
                    typography(ui, TextKind::Secondary, i18n::text(
                        self.ctl.app_language,
                        "If you confirm, gsdv will start this workspace's agent again without resume. Cancel leaves the terminal as-is.",
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_action(
                            ui,
                            i18n::text(self.ctl.app_language, "Start Without Resume"),
                        )
                        .clicked()
                        {
                            command = Some(DialogCommand::RestartWithoutResume);
                            next_dialog = None;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::Help => {
                    help_dialog_content(
                        ui,
                        current_help_area(
                            self.ctl.current_workspace(),
                            self.ctl.workspace_terminal_drawer_is_open(),
                            self.ctl.helix_drawer_is_open(),
                            self.ctl.layer(LayerKind::Notifications).is_some(),
                        ),
                        self.ctl.app_language,
                    );
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Close")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::Settings => {
                    let language = self.ctl.app_language;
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
                                i18n::text(language, match self.ctl.workspace.theme_mode {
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
                            if language_settings_editor(ui, &mut self.ctl.app_language) {
                                i18n::apply_component_locale(ui.ctx(), self.ctl.app_language);
                                self.ctl.pending_language_settings_save = true;
                            }
                            if default_agent_settings_editor(
                                ui,
                                &mut self.ctl.default_agent_kind,
                                language,
                            ) {
                                self.ctl.workspace.agent_launch.kind = self.ctl.default_agent_kind;
                                self.ctl.pending_default_agent_kind_save = true;
                            }
                            ui.add_space(6.0);
                            let previous_remote_settings =
                                self.ctl.runtime_settings.remote_server_settings();
                            if runtime_settings_editor(ui, &mut self.ctl.runtime_settings, language) {
                                self.ctl.pending_runtime_settings_save = true;
                                if previous_remote_settings
                                    != self.ctl.runtime_settings.remote_server_settings()
                                {
                                    self.ctl.pending_remote_server_restart = true;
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
                            if network_settings_editor(ui, &mut self.ctl.workspace.network_settings, language) {
                                self.ctl.pending_network_settings_save = true;
                            }
                            ui.add_space(6.0);
                            if network_settings_changed_since(
                                self.ctl.network_settings_dialog_baseline.as_ref(),
                                &self.ctl.workspace.network_settings,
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
                    about_dialog_content(ui, self.ctl.app_language);
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Close")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
                AppDialog::Message { message, .. } => {
                    egui_antd::AntScrollArea::vertical()
                        .max_height((ui.available_height() - 42.0).max(80.0))
                        .show(ui, |ui| {
                            typography(ui, TextKind::Body, message);
                        });
                    ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                        if primary_action(ui, i18n::text(self.ctl.app_language, "OK")).clicked() {
                            next_dialog = None;
                        }
                    });
                }
            });

        if next_dialog.as_ref() != Some(&dialog) || command.is_some() {
            self.queue_frontend_event(AppEvent::DialogAction(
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
        let Some(id) = self.ctl.layer_id(LayerKind::Quick) else {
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
                app_dialog_title(&overlay_dialog, self.ctl.app_language),
                Vec2::new(500.0, 260.0),
                app_overlay::AppModal::actions_only(),
                |ui| {
                    ui.horizontal(|ui| {
                        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, theme::warning());
                        ui.vertical(|ui| {
                        typography(ui, TextKind::Strong, i18n::text(
                                self.ctl.app_language,
                                "You have unsaved workflow changes",
                            ));
                        typography(ui, TextKind::Secondary, i18n::text(
                            self.ctl.app_language,
                            "Save both panes before switching, discard edits, or stay here.",
                        ));
                    });
                    });
                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Cancel"))
                            .clicked()
                        {
                            close = true;
                        }
                        if secondary_action(ui, i18n::text(self.ctl.app_language, "Discard"))
                            .clicked()
                        {
                            command = Some(DialogCommand::DiscardWorkflowThenSelect(
                                target.clone(),
                                open_mode,
                            ));
                            close = true;
                        }
                        if primary_action(ui, i18n::text(self.ctl.app_language, "Save")).clicked() {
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
            self.queue_frontend_event(AppEvent::DialogAction(id, DialogAction::Quick(command)));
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
        if self.ctl.top_input_layer().is_none_or(|(top, _)| top != id) {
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
                }) = self.ctl.overlays.get_mut(id)
                else {
                    return;
                };
                if dialog.workspace_target_mut().map(|index| *index) != target {
                    return;
                }

                let same_form = matches!((self.ctl.layer(LayerKind::App), &next),
                    (Some(AppLayer::App(old)), Some(new)) if std::mem::discriminant(old) == std::mem::discriminant(new));
                let restart_network = matches!(
                    self.ctl.layer(LayerKind::App),
                    Some(AppLayer::App(AppDialog::Settings))
                ) && !matches!(next, Some(AppDialog::Settings))
                    && network_settings_changed_since(
                        self.ctl.network_settings_dialog_baseline.as_ref(),
                        &self.ctl.workspace.network_settings,
                    );
                if same_form && let Some(next) = next {
                    self.ctl.overlays.get_mut(id).unwrap().layer = AppLayer::App(next);
                } else {
                    self.ctl.set_active_app_dialog(next);
                }
                if restart_network {
                    self.ctl.restart_open_terminal_hosts_for_network_settings();
                }
                if let Some(command) = command {
                    self.apply_dialog_command(ctx, command);
                }
                if !matches!(
                    self.ctl.layer(LayerKind::App),
                    Some(AppLayer::App(AppDialog::AddSubagent { .. }))
                ) {
                    self.ctl.pending_workflow_agent_binding = None;
                }
            }
            DialogAction::Quick(command) => {
                self.ctl.set_workflow_quick_overlay_dialog(None);
                if let Some(command) = command {
                    self.apply_dialog_command(ctx, command);
                }
            }
        }
    }

    /// 执行通过实例校验的按钮动作，例如 Save -> 保存文档并切换。
    fn apply_dialog_command(&mut self, ctx: &egui::Context, command: DialogCommand) {
        match command {
            DialogCommand::NmkAgent(path, id, action) => {
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                    RuntimeEvent::AgentAction(path, id, action),
                )))
            }
            DialogCommand::NmkWorkspaceModels(path, models, defaults) => {
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                    RuntimeEvent::WorkspaceModels(path, models, defaults),
                )));
            }
            DialogCommand::Outline(action) => {
                self.handle_outline_action(ctx, action);
            }
            DialogCommand::OpenRecentHelixTarget(target) => {
                self.open_recent_agent_helix_target(ctx, target);
            }
            DialogCommand::SaveThenOpen(target) => {
                self.ctl.save_active_document();
                if self
                    .ctl
                    .active_document()
                    .is_none_or(|document| document.save_error.is_none())
                {
                    self.ctl.open_file_now(target);
                }
            }
            DialogCommand::DiscardThenOpen(target) => {
                self.discard_and_open_file(target);
            }
            DialogCommand::SaveWorkflowThenSelect(target, open_mode) => {
                self.ctl
                    .save_active_workflow_step_with_mode(Some(target), open_mode);
            }
            DialogCommand::DiscardWorkflowThenSelect(target, open_mode) => {
                self.ctl
                    .open_workflow_target_now_with_mode(target, open_mode);
            }
            DialogCommand::MutateWorkflow(request) => {
                self.ctl.request_workflow_mutation(request);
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
                self.ctl.close_workspace(index);
            }
            DialogCommand::CloseAgentColumn(index, column_id) => {
                self.ctl.remove_agent_column(index, &column_id);
            }
            DialogCommand::CloseAgent(index, id) => {
                self.ctl.remove_subagent(index, &id);
            }
            DialogCommand::RenameAgent(index, id, name) => {
                self.ctl.rename_subagent(index, &id, name);
            }
            DialogCommand::CloseAgentRow(index, row_index) => {
                self.ctl.remove_agent_row(index, row_index);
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
                    .ctl
                    .pending_workflow_agent_binding
                    .take()
                    .filter(|(binding_ws, _)| {
                        self.ctl.workspace.slot_index(*binding_ws) == Some(index)
                    })
                    .map(|(_, binding)| binding);
                if let Some(binding) = workflow_binding {
                    self.ctl.add_workflow_agent(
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
                    self.ctl.add_subagent(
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
                self.ctl.restart_agent_slot(index, slot, resume);
            }
            DialogCommand::SwitchAgent(index, slot, next_kind) => {
                self.ctl.switch_agent_slot_kind(index, slot, next_kind);
            }
            DialogCommand::SetAgentModel(index, slot, model) => {
                self.ctl.set_agent_slot_model(index, slot, model);
            }
            DialogCommand::SetAgentModelProvider(index, slot, model_provider) => {
                self.ctl
                    .set_agent_slot_model_provider(index, slot, model_provider);
            }
            DialogCommand::SetAgentWorkDir(index, slot, work_dir) => {
                self.ctl.set_agent_slot_work_dir(index, slot, work_dir);
            }
            DialogCommand::SetAgentHelixWorkDir(index, slot, work_dir) => {
                self.ctl
                    .set_agent_slot_helix_work_dir(index, slot, work_dir);
            }
            DialogCommand::ConfirmThemeSwitch(mode) => {
                self.apply_theme_switch(ctx, mode);
                self.restart_active_agent_after_theme_switch(ctx);
            }
            DialogCommand::RestartWithoutResume => {
                self.restart_active_agent_without_resume(ctx);
            }
        }
    }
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
                        action: "Close popups",
                        area: "Dialog or popup",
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
                        action: "Toggle Helix drawer",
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
    helix_open: bool,
    notifications_open: bool,
) -> &'static str {
    if notifications_open {
        return "Notifications";
    }
    let Some(workspace) = workspace else {
        return "Global";
    };
    if helix_open || workspace_terminal_open {
        return "Terminal";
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

/// A clickable settings heading, e.g. Provider applies only to Codex rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RoleColumn {
    /// Agent for all three roles.
    Agent,
    /// Model for each row's effective agent.
    Model,
    /// Reasoning effort supported by the effective agent.
    Effort,
    /// Codex backend override.
    Provider,
}

/// Edit one column of the current draft, e.g. setting xhigh skips Claude rows.
fn role_column_header(
    ui: &mut Ui,
    title: &str,
    column: RoleColumn,
    language: AppLanguage,
    models: &mut gsdv_core::nmk_model::NmkWorkspaceModels,
    inherited: AgentKind,
    text: &mut String,
) {
    use gsdv_core::nmk_model::{Effort, NmkRole};
    let any_codex = NmkRole::ALL
        .iter()
        .any(|&role| models.role(role).agent.unwrap_or(inherited) == AgentKind::Codex);
    let header = ui.add_enabled(
        column != RoleColumn::Provider || any_codex,
        egui::Button::new(title),
    );
    if header.clicked() {
        text.clear();
    }
    egui::Popup::from_toggle_button_response(&header)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| match column {
            RoleColumn::Agent => {
                for agent in [None, Some(AgentKind::Codex), Some(AgentKind::Claude)] {
                    if ui
                        .button(agent.map(AgentKind::title).unwrap_or("D"))
                        .clicked()
                    {
                        for setting in &mut models.roles {
                            setting.agent = agent;
                        }
                        ui.close();
                    }
                }
            }
            RoleColumn::Effort => {
                let kind = if any_codex {
                    AgentKind::Codex
                } else {
                    AgentKind::Claude
                };
                for value in
                    std::iter::once(None).chain(Effort::levels(kind).iter().copied().map(Some))
                {
                    if ui.button(value.map_or("D", Effort::as_str)).clicked() {
                        for setting in &mut models.roles {
                            let kind = setting.agent.unwrap_or(inherited);
                            if value.is_none_or(|level| level.supported(kind)) {
                                setting.models.get_mut(kind).effort = value;
                            }
                        }
                        ui.close();
                    }
                }
            }
            RoleColumn::Model | RoleColumn::Provider => {
                let field = ui.add(egui_antd::Input::new(text).placeholder("D").width(180.0));
                if header.clicked() {
                    field.request_focus();
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(i18n::text(language, "Apply")).clicked() || enter {
                    for setting in &mut models.roles {
                        let kind = setting.agent.unwrap_or(inherited);
                        if column == RoleColumn::Model {
                            setting.models.get_mut(kind).model.clone_from(text);
                        } else if kind == AgentKind::Codex {
                            setting.provider.clone_from(text);
                        }
                    }
                    ui.close();
                }
            }
        });
}

/// Arrange role defaults in one table, e.g. switching M to Claude shows its Claude model and effort.
fn nmk_model_table(
    ui: &mut Ui,
    language: AppLanguage,
    models: &mut gsdv_core::nmk_model::NmkWorkspaceModels,
    inherited: AgentKind,
    column_text: &mut String,
) {
    use gsdv_core::nmk_model::NmkRole;
    let text_width = ((ui.available_width() - 430.0) / 2.0).clamp(70.0, 160.0);
    egui::Grid::new("nmk_role_defaults")
        .num_columns(5)
        .spacing([10.0, 8.0])
        .show(ui, |ui| {
            ui.label("");
            for (title, column) in [
                ("Agent", RoleColumn::Agent),
                ("Model", RoleColumn::Model),
                ("Effort", RoleColumn::Effort),
                ("Provider", RoleColumn::Provider),
            ] {
                role_column_header(
                    ui,
                    i18n::text(language, title),
                    column,
                    language,
                    models,
                    inherited,
                    column_text,
                );
            }
            ui.end_row();
            for role in NmkRole::ALL {
                let name = role.title();
                ui.label(name);
                let setting = models.role_mut(role);
                settings_select(
                    ui,
                    name,
                    "Agent",
                    &mut setting.agent,
                    &[None, Some(AgentKind::Codex), Some(AgentKind::Claude)],
                    |value| value.map(AgentKind::title).unwrap_or("D"),
                );
                let kind = setting.agent.unwrap_or(inherited);
                let model = setting.models.get_mut(kind);
                ui.add(
                    egui_antd::Input::new(&mut model.model)
                        .placeholder("D")
                        .width(text_width),
                );
                ui.push_id(name, |ui| {
                    nmk_effort_select(ui, kind, &mut model.effort, "D")
                });
                if kind == AgentKind::Codex {
                    ui.add(
                        egui_antd::Input::new(&mut setting.provider)
                            .placeholder("D")
                            .width(text_width),
                    );
                } else {
                    ui.label("-");
                }
                ui.end_row();
            }
        });
    ui.horizontal(|ui| {
        ui.label(i18n::text(language, "Shared Codex provider"));
        ui.add(
            egui_antd::Input::new(&mut models.model_provider)
                .placeholder("D")
                .width(180.0),
        );
    });
}

/// Edit the store-wide values inherited at launch, e.g. a blank Codex K effort shows high.
fn nmk_global_defaults(
    ui: &mut Ui,
    language: AppLanguage,
    defaults: &mut gsdv_core::nmk_model::NmkDefaults,
    workspace: AgentKind,
    provider: Option<&str>,
) {
    use gsdv_core::nmk_model::{Effort, NmkRole, default_model};
    ui.separator();
    ui.label(i18n::text(
        language,
        "Global defaults · D inherits · next agent launch",
    ));
    ui.horizontal(|ui| {
        ui.label(i18n::text(language, "Agent"));
        settings_select(
            ui,
            "global-nmk-agent",
            "Agent",
            &mut defaults.agent,
            &[None, Some(AgentKind::Codex), Some(AgentKind::Claude)],
            |v| {
                v.map(AgentKind::title).unwrap_or(match workspace {
                    AgentKind::Codex => "D (Codex)",
                    AgentKind::Claude => "D (Claude)",
                })
            },
        );
        ui.label(i18n::text(language, "Codex provider"));
        ui.add(
            egui_antd::Input::new(&mut defaults.provider)
                .placeholder(provider.unwrap_or(i18n::text(language, "Codex CLI default")))
                .width(180.0),
        );
    });
    egui::Grid::new("nmk_global_roles")
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            ui.label("");
            for kind in AgentKind::all() {
                ui.label(format!(
                    "{} {}",
                    kind.title(),
                    i18n::text(language, "Model")
                ));
                ui.label(format!(
                    "{} {}",
                    kind.title(),
                    i18n::text(language, "Effort")
                ));
            }
            ui.end_row();
            for role in NmkRole::ALL {
                ui.label(role.title());
                for kind in AgentKind::all() {
                    let setting = defaults.roles[role.index()].get_mut(kind);
                    ui.add(
                        egui_antd::Input::new(&mut setting.model)
                            .placeholder(default_model(role, kind))
                            .width(130.0),
                    );
                    ui.push_id((role.title(), kind.title()), |ui| {
                        nmk_effort_select(
                            ui,
                            kind,
                            &mut setting.effort,
                            effort_default_label(Effort::default_for(role, kind)),
                        )
                    });
                }
                ui.end_row();
            }
        });
    ui.horizontal(|ui| {
        let label = i18n::text(language, "Suite concurrency (global)");
        ui.label(label);
        let mut value = defaults.suite_concurrency.map(|n| n.get() as f64);
        let fallback = gsdv_core::nmk_run_slots::default_limit().to_string();
        if egui_antd::input_number_optional(
            ui,
            label,
            &mut value,
            1.0..=usize::MAX as f64,
            egui_antd::InputNumberFieldOptions {
                number: egui_antd::InputNumberOptions {
                    precision: Some(0),
                    step: 1.0,
                    ..Default::default()
                },
                hide_label: true,
                placeholder: &fallback,
                width: 100.0,
                ..Default::default()
            },
        )
        .changed()
        {
            defaults.suite_concurrency =
                value.and_then(|n| std::num::NonZeroUsize::new(n as usize));
        }
    });
}

/// Label of an unset effort naming the built-in level, e.g. XHigh -> "D (xhigh)".
fn effort_default_label(level: gsdv_core::nmk_model::Effort) -> &'static str {
    use gsdv_core::nmk_model::Effort;
    match level {
        Effort::Medium => "D (medium)",
        Effort::High => "D (high)",
        Effort::XHigh => "D (xhigh)",
    }
}

/// Select the effort in one role's row, e.g. Default (xhigh) clears the Codex N override.
fn nmk_effort_select(
    ui: &mut Ui,
    kind: AgentKind,
    value: &mut Option<gsdv_core::nmk_model::Effort>,
    fallback: &'static str,
) {
    use gsdv_core::nmk_model::Effort;
    let levels: Vec<_> = std::iter::once(None)
        .chain(Effort::levels(kind).iter().copied().map(Some))
        .collect();
    let mut selected = value.filter(|level| level.supported(kind));
    if settings_select(ui, "effort", "Effort", &mut selected, &levels, |level| {
        level.map_or(fallback, Effort::as_str)
    }) {
        *value = selected;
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
        settings_field(
            ui,
            i18n::text(language, "Auto go after idle minutes"),
            |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Auto go after idle minutes"),
                    &mut settings.agent_busy_auto_go_minutes,
                    data::MIN_AGENT_BUSY_AUTO_GO_MINUTES..=data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
                    1.0,
                    "",
                );
            },
        );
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
        settings_field(
            ui,
            i18n::text(language, "Warning remaining percent"),
            |ui| {
                changed |= settings_number(
                    ui,
                    i18n::text(language, "Warning remaining percent"),
                    &mut settings.pomodoro_warning_remaining_percent,
                    data::MIN_POMODORO_WARNING_REMAINING_PERCENT
                        ..=data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
                    1.0,
                    "%",
                );
            },
        );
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

fn about_dialog_content(ui: &mut Ui, language: AppLanguage) {
    let tr = |key| i18n::text(language, key);
    ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
    settings_card(ui, |ui| {
        ui.horizontal_top(|ui| {
            pill_icon(ui, "g", theme::primary());
            ui.vertical(|ui| {
                typography(ui, TextKind::Title, APP_NAME);
                typography(
                    ui,
                    TextKind::Secondary,
                    i18n::text_with_arg(language, "Version {version}", "{version}", APP_VERSION),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                badge(ui, tr("egui desktop"), theme::primary());
            });
        });
    });

    ui.add_space(2.0);
    typography(ui, TextKind::Body, tr(APP_DESCRIPTION));
    ui.add_space(6.0);

    egui_antd::AntScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            about_row(
                ui,
                tr("Workspace"),
                tr("Rail, outline tree, Markdown editor, rendered preview, embedded Agent, and workspace terminal."),
            );
            about_row(
                ui,
                tr("Runtime"),
                tr("Single-process eframe app with direct alacritty_terminal embedded child processes."),
            );
            let graphics = format!(
                "wgpu · {}",
                crate::workspace::gpu::selected_adapter().unwrap_or(tr("adapter not selected yet"))
            );
            about_row(ui, tr("Graphics"), &graphics);
            about_row(
                ui,
                tr("Storage"),
                tr("Workspace metadata and UI state are persisted under ~/.gsdv/store."),
            );
            about_row(
                ui,
                tr("Design"),
                tr("Light desktop workspace, dense navigation, shallow borders, and keyboard-first routing."),
            );
            open_source_licenses(ui, language);
            ui.add_space(8.0);
            typography(ui, TextKind::Secondary, APP_COPYRIGHT);
        });
}

/// About's "Open-source licenses" entry: the notice of the TeX files and
/// fonts that gsdv embeds (`texbundle::THIRD_PARTY`) and every license
/// text (`texbundle::LICENSES`), each collapsed under its own header; OFL
/// 1.1 and the Unicode license ask for them to travel with every copy.
/// Example: click "Open-source licenses" -> "THIRD_PARTY.md" and 11
/// license headers; click "OFL-1.1-amsfonts.txt" -> its text.
fn open_source_licenses(ui: &mut Ui, language: AppLanguage) {
    let id = egui::Id::unique("about_open_source_licenses");
    egui_antd::collapse(ui, id, i18n::text(language, "Open-source licenses"), |ui| {
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Formulas and TikZ pictures use these bundled TeX files and fonts.",
            ),
        );
        let notices = std::iter::once(("THIRD_PARTY.md", texbundle::THIRD_PARTY))
            .chain(texbundle::LICENSES.iter().copied());
        for (name, text) in notices {
            egui_antd::collapse(ui, id.with(name), name, |ui| {
                ui.label(egui::RichText::new(text).monospace());
            });
        }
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

pub(super) use shared::dialogs::*;
