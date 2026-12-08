//! workflow tree 和片段编辑业务。

use super::*;
pub(super) use gsdv_core::workspace::model::workflow::*;

/// 子仓库的 Workflow 逻辑路径使用斜杠。例：`services\\api` → `services/api`。
fn workflow_repo_copy_parts(repo_path: &Path) -> Vec<String> {
    (!repo_path.as_os_str().is_empty())
        .then(|| repo_path.to_string_lossy().replace('\\', "/"))
        .into_iter()
        .collect()
}

impl GsdvGuiApp {
    /// 绘制通用 Workflow Agent 右键菜单项。
    ///
    /// 适用场景：Outline 与 Quick Modal 共用。例：已有 Agent -> Agent + Destroy Agent。
    pub(super) fn workflow_agent_context_items(
        &self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        selection: &WorkflowSelectionTarget,
        action: &mut Option<WorkflowAgentUiAction>,
    ) {
        let Some(binding) = crate::workspace::workflow::workflow_agent_binding(tree, selection)
        else {
            return;
        };
        if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Agent")).clicked() {
            *action = Some(WorkflowAgentUiAction::Open(selection.clone()));
            ui.close();
        }
        let exists = self
            .common
            .workspace
            .workspaces
            .get(self.active_workspace())
            .is_some_and(|workspace| {
                workspace
                    .subagents
                    .iter()
                    .any(|agent| agent.workflow_target.as_ref() == Some(&binding.target))
            });
        if exists
            && egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Destroy Agent"))
                .clicked()
        {
            *action = Some(WorkflowAgentUiAction::Destroy(selection.clone()));
            ui.close();
        }
        egui_antd::divider_with(
            ui,
            egui_antd::DividerOptions {
                size: egui_antd::Size::Small,
                ..Default::default()
            },
        );
    }

    /// 执行 Workflow 右键菜单产生的 Agent 动作。
    ///
    /// 适用场景：render 完成后再修改 app 状态。例：Destroy -> 稳定 target 批量清理。
    pub(super) fn apply_workflow_agent_ui_action(
        &mut self,
        ctx: &egui::Context,
        tree: &WorkflowTree,
        action: WorkflowAgentUiAction,
    ) {
        match action {
            WorkflowAgentUiAction::Open(selection) => {
                self.request_workflow_agent(ctx, selection);
            }
            WorkflowAgentUiAction::Destroy(selection) => {
                if let Some(binding) =
                    crate::workspace::workflow::workflow_agent_binding(tree, &selection)
                {
                    self.destroy_workflow_agent(ctx, self.active_workspace(), &binding.target);
                }
            }
        }
    }

    /// 若当前选择正显示 Workflow Agent，则绘制 terminal surface 并返回 true。
    ///
    /// 适用场景：宽版 Column View 与窄版 Quick Modal 共用。例：Markdown 按钮 -> 返回普通编辑器。
    pub(super) fn workflow_agent_workbench_surface(
        &mut self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        selected: Option<&WorkflowSelectionTarget>,
    ) -> bool {
        let active_target = self
            .common
            .workflow_states
            .get(self.active_workspace())
            .and_then(|state| state.active_agent_target.clone());
        let selected_binding = selected.and_then(|selection| {
            crate::workspace::workflow::workflow_agent_binding(tree, selection)
        });
        let active_agent = active_target
            .filter(|target| {
                selected_binding
                    .as_ref()
                    .is_some_and(|binding| binding.target == *target)
            })
            .and_then(|target| {
                self.common
                    .workspace
                    .workspaces
                    .get(self.active_workspace())?
                    .subagents
                    .iter()
                    .find(|agent| agent.workflow_target.as_ref() == Some(&target))
                    .cloned()
                    .map(|agent| (target, agent))
            });
        let Some((target, agent)) = active_agent else {
            return false;
        };
        let slot = AgentSlotId::Subagent(agent.id.clone());
        let mut show_markdown = false;
        let mut destroy = false;
        let mut agent_action = None;
        let header = ui.horizontal(|ui| {
            egui_antd::typography(ui, egui_antd::TextKind::Strong, &agent.name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui_antd::Button::new("Markdown").size(egui_antd::Size::Small))
                    .clicked()
                {
                    show_markdown = true;
                }
            });
        });
        egui_antd::context_menu(ui, &header.response, |ui| {
            agent_slot_context_menu(
                ui,
                slot.clone(),
                self.agent_slot_manually_stopped(self.active_workspace(), &slot),
                agent.agent_kind,
                agent.agent_model.as_deref(),
                agent.agent_model_provider.as_deref(),
                agent.agent_effort.as_deref(),
                agent.agent_fast_mode,
                agent.agent_work_dir.as_deref(),
                agent.helix_work_dir.as_deref(),
                Some(agent.name.as_str()),
                agent.session_id.as_deref(),
                None,
                false,
                false,
                &mut agent_action,
                self.common.app_language,
            );
            egui_antd::divider_with(
                ui,
                egui_antd::DividerOptions {
                    size: egui_antd::Size::Small,
                    ..Default::default()
                },
            );
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Destroy Agent"))
                .clicked()
            {
                destroy = true;
                ui.close();
            }
        });
        if let Some(action) = agent_action {
            self.handle_agent_tab_action(ui.ctx(), action);
        }
        if destroy {
            self.destroy_workflow_agent(ui.ctx(), self.active_workspace(), &target);
            return false;
        }
        egui_antd::divider_with(
            ui,
            egui_antd::DividerOptions {
                size: egui_antd::Size::Small,
                ..Default::default()
            },
        );
        if show_markdown {
            if let Some(state) = self
                .common
                .workflow_states
                .get_mut(self.common.router.current().workspace_index)
                && state.active_agent_target.as_ref() == Some(&target)
            {
                state.active_agent_target = None;
            }
            return false;
        }
        self.agent_terminal_host_surface(ui, slot, None, true);
        true
    }

    /// 切换左侧面板 tab，并在进入 workflow 时派发加载任务。
    pub(super) fn set_outline_panel_tab(&mut self, ctx: &egui::Context, tab: OutlinePanelTab) {
        if !self.set_outline_panel_tab_only(ctx, tab) {
            return;
        }
        match tab {
            OutlinePanelTab::Outline => self.route_outline_tab_to_agent(),
            OutlinePanelTab::Workflow => self.route_workflow_tab_to_task_surface(ctx),
        }
    }

    /// 只切换左侧面板 tab，不改变右侧 surface。
    fn set_outline_panel_tab_only(&mut self, ctx: &egui::Context, tab: OutlinePanelTab) -> bool {
        let Some(current_tab) = self
            .common
            .outline_panel_tabs
            .get_mut(self.common.router.current().workspace_index)
        else {
            return false;
        };
        if *current_tab == tab {
            return false;
        }
        *current_tab = tab;
        if tab == OutlinePanelTab::Workflow {
            self.request_workflow_tree_refresh(ctx, self.active_workspace());
        }
        self.request_app_repaint();
        true
    }

    /// 在可见侧栏中切换 tab；侧栏折叠时改为打开 workflow modal。
    ///
    /// 适用场景：普通状态 `Alt/Cmd+Z` 根据本地 Outline 状态选择 surface。
    /// 例：`outline collapsed -> toggle WorkflowQuickModal`。
    pub(super) fn toggle_outline_workflow_tab(&mut self, ctx: &egui::Context) {
        if self
            .current_workspace()
            .is_some_and(|workspace| workspace.outline_panel_collapsed)
        {
            self.toggle_workflow_quick_modal(ctx);
            return;
        }
        let Some(current_tab) = self
            .common
            .outline_panel_tabs
            .get(self.active_workspace())
            .copied()
        else {
            return;
        };
        let next_tab = match current_tab {
            OutlinePanelTab::Outline => OutlinePanelTab::Workflow,
            OutlinePanelTab::Workflow => OutlinePanelTab::Outline,
        };
        self.set_outline_panel_tab(ctx, next_tab);
    }

    /// Toggles the fullscreen workflow quick modal without changing the main center mode.
    ///
    /// Example: fullscreen `Alt+Z` -> open modal and restore the last task selection.
    pub(super) fn toggle_workflow_quick_modal(&mut self, ctx: &egui::Context) {
        if matches!(
            self.active_app_dialog(),
            Some(AppDialog::WorkflowQuickModal)
        ) {
            self.set_active_app_dialog(None);
            return;
        }
        self.request_workflow_tree_refresh(ctx, self.active_workspace());
        if let Some(target) = self.workflow_task_surface_target_to_restore() {
            self.request_workflow_quick_target(ctx, target);
        } else if let Some(state) = self
            .common
            .workflow_states
            .get_mut(self.common.router.current().workspace_index)
        {
            state.pending_task_restore_after_load = Some(WorkflowTargetOpenMode::QuickModal);
            self.set_active_app_dialog(Some(AppDialog::WorkflowQuickModal));
        }
    }

    /// 切到普通 outline 时显示 Agent surface。
    fn route_outline_tab_to_agent(&mut self) {
        let Some(workspace) = self.current_workspace_mut() else {
            return;
        };
        workspace.previous_center_mode = CenterMode::Agent;
        self.set_workspace_mode(self.active_workspace(), CenterMode::Agent);
        self.persist_workspaces();
    }

    /// 切到 workflow 时恢复最近 task 并显示 task 工作台。
    fn route_workflow_tab_to_task_surface(&mut self, ctx: &egui::Context) {
        let Some(workspace) = self.current_workspace_mut() else {
            return;
        };
        workspace.previous_center_mode = CenterMode::Editor;
        self.set_workspace_mode(self.active_workspace(), CenterMode::Editor);
        self.persist_workspaces();
        if let Some(target) = self.workflow_task_surface_target_to_restore() {
            self.request_workflow_target(ctx, target);
        } else if let Some(state) = self
            .common
            .workflow_states
            .get_mut(self.common.router.current().workspace_index)
        {
            state.pending_task_restore_after_load = Some(WorkflowTargetOpenMode::Workspace);
        }
    }

    /// 返回切回 workflow 时要恢复的 task 工作台目标。
    fn workflow_task_surface_target_to_restore(&self) -> Option<WorkflowSelectionTarget> {
        self.workflow_task_surface_target_to_restore_for(self.active_workspace())
    }

    /// 当前 workspace 是否正在显示 workflow step 片段编辑器。
    pub(super) fn workflow_step_editor_visible(&self) -> bool {
        self.common
            .outline_panel_tabs
            .get(self.active_workspace())
            .is_some_and(|tab| *tab == OutlinePanelTab::Workflow)
            && self
                .common
                .workflow_states
                .get(self.active_workspace())
                .and_then(|state| state.editor.as_ref())
                .is_some()
    }

    /// 当前 workspace 是否正在显示 workflow task 工作台。
    pub(super) fn workflow_task_surface_visible(&self) -> bool {
        if self.current_workspace().is_some_and(|ws| {
            ws.nmk.enabled
                && self
                    .common
                    .workspace
                    .nmk_views
                    .get(&ws.path)
                    .is_some_and(|view| view.preview_step.is_some())
        }) {
            return true;
        }
        self.common
            .outline_panel_tabs
            .get(self.active_workspace())
            .is_some_and(|tab| *tab == OutlinePanelTab::Workflow)
            && self
                .common
                .workflow_states
                .get(self.active_workspace())
                .and_then(|state| state.selected.as_ref())
                .is_some_and(|target| {
                    matches!(
                        target,
                        WorkflowSelectionTarget::Task { .. } | WorkflowSelectionTarget::Step { .. }
                    )
                })
    }

    /// 当前 workflow step 片段是否有未保存修改。
    pub(super) fn workflow_step_editor_dirty(&self) -> bool {
        self.common
            .workflow_states
            .get(self.active_workspace())
            .is_some_and(|state| {
                state
                    .task_editor
                    .as_ref()
                    .is_some_and(WorkflowTaskEditor::is_dirty)
                    || state
                        .editor
                        .as_ref()
                        .is_some_and(WorkflowStepEditor::is_dirty)
            })
    }

    /// 复制当前选中的 workflow 逻辑路径。
    pub(super) fn copy_selected_workflow_path(&mut self, ctx: &egui::Context) {
        let Some(path) = self.selected_workflow_copy_path() else {
            return;
        };
        ctx.copy_text(path);
        self.push_toast(
            i18n::text(self.common.app_language, "Workflow path copied"),
            theme::success(),
        );
    }

    /// 返回当前选中 workflow 节点的逻辑路径。
    fn selected_workflow_copy_path(&self) -> Option<String> {
        if !self.workflow_copy_context_active() {
            return None;
        }
        let state = self.common.workflow_states.get(self.active_workspace())?;
        let selected = state.selected.as_ref()?;
        let tree = state.tree.as_ref()?;
        match selected {
            WorkflowSelectionTarget::WorkspaceRoot { root_path } => workflow_trees(tree)
                .find(|tree| tree.root_path == *root_path)
                .map(|tree| {
                    let mut parts = workflow_repo_copy_parts(&tree.repo_path);
                    parts.push("root.md".to_string());
                    workflow_copy_path_from_parts(&parts)
                }),
            WorkflowSelectionTarget::Project { root_path } => {
                workflow_trees(tree).find_map(|tree| {
                    tree.projects
                        .iter()
                        .find(|project| project.root_path == *root_path)
                        .map(|project| {
                            let mut parts = workflow_repo_copy_parts(&tree.repo_path);
                            parts.push(project.label.clone());
                            workflow_copy_path_from_parts(&parts)
                        })
                })
            }
            WorkflowSelectionTarget::Task { task_path } => {
                workflow_task_copy_path_from_tree(tree, task_path)
            }
            WorkflowSelectionTarget::Step {
                task_path,
                step_path,
            } => workflow_step_copy_path_from_tree(tree, task_path, step_path),
        }
    }

    /// 判断当前 UI 是否允许复制 workflow selection 路径。
    fn workflow_copy_context_active(&self) -> bool {
        matches!(
            self.active_app_dialog(),
            Some(AppDialog::WorkflowQuickModal)
        ) || self
            .common
            .outline_panel_tabs
            .get(self.active_workspace())
            .is_some_and(|tab| *tab == OutlinePanelTab::Workflow)
    }

    /// 手动重新扫描指定 workspace 的子 repo workflow。
    ///
    /// 适用场景：Work-flow tab 右键菜单显式发现新增 repo。
    /// 例：运行期间新增 `services/api/.git` -> 扫描后加入 tree。
    pub(super) fn request_sub_workflow_scan(&mut self, ctx: &egui::Context, index: usize) {
        self.request_workflow_tree_refresh_with_scan(ctx, index, true);
    }

    /// 请求打开 workflow 目标，必要时先弹出未保存片段确认。
    pub(super) fn request_workflow_target(
        &mut self,
        ctx: &egui::Context,
        target: WorkflowSelectionTarget,
    ) {
        self.request_workflow_target_with_mode(ctx, target, WorkflowTargetOpenMode::Workspace);
    }

    /// 请求在 quick modal 内打开 workflow 目标，不改背后的 workspace surface。
    pub(super) fn request_workflow_quick_target(
        &mut self,
        ctx: &egui::Context,
        target: WorkflowSelectionTarget,
    ) {
        self.request_workflow_target_with_mode(ctx, target, WorkflowTargetOpenMode::QuickModal);
    }

    /// 按指定 UI 影响范围请求打开 workflow 目标。
    pub(super) fn request_workflow_target_with_mode(
        &mut self,
        ctx: &egui::Context,
        target: WorkflowSelectionTarget,
        open_mode: WorkflowTargetOpenMode,
    ) {
        if self.workflow_switch_requires_save(&target) {
            if open_mode == WorkflowTargetOpenMode::QuickModal {
                self.set_active_app_dialog(Some(AppDialog::WorkflowQuickModal));
                self.set_workflow_quick_overlay_dialog(Some(AppDialog::WorkflowUnsavedSwitch {
                    target,
                    open_mode,
                }));
                return;
            }
            self.set_active_app_dialog(Some(AppDialog::WorkflowUnsavedSwitch {
                target,
                open_mode,
            }));
            return;
        }
        self.open_workflow_target_now_with_mode(ctx, target, open_mode);
    }

    /// 判断切换目标是否会丢弃当前 workflow 未保存内容。
    fn workflow_switch_requires_save(&self, target: &WorkflowSelectionTarget) -> bool {
        let Some(state) = self.common.workflow_states.get(self.active_workspace()) else {
            return false;
        };
        if let Some(task_editor) = state.task_editor.as_ref()
            && task_editor.is_dirty()
            && workflow_target_task_path(target) != Some(task_editor.task_path.as_path())
        {
            return true;
        }
        if let Some(editor) = state.editor.as_ref()
            && editor.is_dirty()
            && editor.target != *target
        {
            return true;
        }
        false
    }
}

/// 返回 workflow 目标所属的 task 路径。
fn workflow_target_task_path(target: &WorkflowSelectionTarget) -> Option<&Path> {
    match target {
        WorkflowSelectionTarget::Task { task_path }
        | WorkflowSelectionTarget::Step { task_path, .. } => Some(task_path.as_path()),
        WorkflowSelectionTarget::WorkspaceRoot { .. } | WorkflowSelectionTarget::Project { .. } => {
            None
        }
    }
}

/// 从 workflow tree 里生成 task 的复制路径。
fn workflow_task_copy_path_from_tree(tree: &WorkflowTree, task_path: &Path) -> Option<String> {
    workflow_trees(tree).find_map(|tree| {
        tree.projects.iter().find_map(|project| {
            project
                .tasks
                .iter()
                .find(|task| task.path == task_path)
                .map(|task| {
                    let mut parts = workflow_repo_copy_parts(&tree.repo_path);
                    parts.push(project.label.clone());
                    parts.push(task.label.clone());
                    workflow_copy_path_from_parts(&parts)
                })
        })
    })
}

/// 从 workflow tree 里生成 step 的复制路径。
fn workflow_step_copy_path_from_tree(
    tree: &WorkflowTree,
    task_path: &Path,
    step_path: &[usize],
) -> Option<String> {
    workflow_trees(tree).find_map(|tree| {
        tree.projects.iter().find_map(|project| {
            project.tasks.iter().find_map(|task| {
                if task.path != task_path {
                    return None;
                }
                let mut parts = workflow_repo_copy_parts(&tree.repo_path);
                parts.push(project.label.clone());
                parts.push(task.label.clone());
                parts.extend(workflow_step_titles_at_path(&task.steps, step_path)?);
                Some(workflow_copy_path_from_parts(&parts))
            })
        })
    })
}

/// 返回 step 路径上的各级 step 标题。
fn workflow_step_titles_at_path(nodes: &[WorkflowStepNode], path: &[usize]) -> Option<Vec<String>> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get(*first)?;
    let mut titles = vec![node.title.clone()];
    if !rest.is_empty() {
        titles.extend(workflow_step_titles_at_path(&node.children, rest)?);
    }
    Some(titles)
}

pub(super) use shared::workflow::*;
