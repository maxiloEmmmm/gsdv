//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
use gsdv_core::nmk_canvas::NmkCanvasAction;
pub(super) use gsdv_core::workspace::nmk::WorkspaceNodes;
impl GsdvGuiApp {
    /// Resume agents for the desktop workspace after selection, e.g. tab A → tab B.
    pub(super) fn enter_nmk_workspace(&mut self) {
        let active = self.active_workspace();
        self.common.workspace.resume_nmk_workspace(active);
    }

    /// Present one conversation beside the graph, e.g. a selected M leaves the other agents unrendered.
    pub(super) fn nmk_surface(&mut self, ui: &mut Ui) {
        let index = self.active_workspace();
        let path = self.common.workspace.slots[index].data.path.clone();
        let selected = self
            .common
            .workspace
            .nmk_view(&path)
            .and_then(|view| view.selected.clone());
        let empty = WorkspaceNodes::default();
        let view = self.common.workspace.nmk_view(&path).unwrap_or(&empty);
        let workspace = &self.common.workspace.slots[index].data;
        if let Some(error) = self
            .common
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .and_then(|s| s.load_error.as_ref())
        {
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, error);
        }
        // 不致命的加载提示（顶层规格不参与 NMK、规格分支不可用的仓库等）。
        if let Some(slot) = self.common.workspace.slots.get(index) {
            for notice in &slot.workflow.notices {
                egui_antd::typography(ui, egui_antd::TextKind::Warning, notice);
            }
        }
        let step_target = view
            .previewed_step()
            .and_then(|step| step.markdown_target());
        let mut node_action = None;
        let mut pause_action = None;
        let mut open_overview = false;
        let language = self.common.app_language;
        if let Some(action) = crate::nmk_canvas::show(
            ui,
            crate::nmk_canvas::DesktopView {
                active_titles: view.active_workflow_titles(&workspace.nmk),
                cache: &view.canvas,
                state: &workspace.nmk,
                startup: view.startup.as_ref(),
                requirements: &view.requirements,
                facts: &view.facts,
                navigation: view.workflow_node.as_deref(),
                selected: selected.as_deref().or(view.preview_step.as_deref()),
                active_manager: view
                    .active_manager
                    .as_deref()
                    .unwrap_or(crate::workspace::nmk_model::FIRST_MANAGER),
                language: self.common.app_language,
            },
            |id| {
                crate::nmk_canvas::NodeActivity::of(
                    self.common.workspace.nmk_node_busy(&path, id),
                    self.common.workspace.nmk_provider_retry(&path, id),
                )
            },
            |ui, id| {
                // The workspace node opens the NMK overview Live Panel.
                if id == crate::workspace::nmk_model::WORKSPACE_N
                    && egui_antd::menu_action(ui, i18n::text(language, "NMK overview")).clicked()
                {
                    ui.close();
                    open_overview = true;
                }
                if let Some(action) = self.nmk_node_agent_menu(ui, id) {
                    node_action = Some((id.to_owned(), action));
                }
                if let Some(action) = self.nmk_pause_menu(ui) {
                    pause_action = Some(action);
                }
            },
        ) {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.clone(), action),
            )));
        }
        let owner = self
            .common
            .workspace
            .nmk_view(&path)
            .and_then(|v| v.workflow_node.clone())
            .or_else(|| {
                self.common
                    .workspace
                    .nmk_view(&path)?
                    .requirements
                    .first()
                    .map(|r| r.id.clone())
            });
        let mut tab_action = None;
        ui.horizontal(|ui| {
            if ui.selectable_label(step_target.is_some(), "MD").clicked() {
                tab_action = owner
                    .clone()
                    .map(|id| NmkCanvasAction::PreviewStep(Some(id)));
            }
            if ui
                .selectable_label(
                    selected.is_some(),
                    i18n::text(self.common.app_language, "Agent"),
                )
                .clicked()
            {
                tab_action = selected.clone().or(owner).map(NmkCanvasAction::Select);
            }
        });
        if let Some(action) = tab_action {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.clone(), action),
            )));
        }
        if let Some(id) = selected.as_deref() {
            self.nmk_terminal_surface(ui, &path, id);
        } else if view.preview_step.as_deref() == Some(crate::workspace::nmk_model::WORKSPACE_N) {
            // The workspace node has no document: its aggregate takes the work pane, under the
            // button that opens the NMK overview Live Panel.
            if ui
                .add(
                    egui_antd::Button::new(i18n::text(language, "NMK overview"))
                        .size(egui_antd::Size::Small)
                        .color(egui_antd::ButtonColor::Primary),
                )
                .clicked()
            {
                open_overview = true;
            }
            let graph = view
                .canvas
                .columns(&workspace.nmk, &view.requirements, &view.facts);
            crate::nmk_canvas::workspace_summary(ui, graph, self.common.app_language);
        }
        if let Some(target) = step_target.as_ref() {
            match target {
                WorkflowSelectionTarget::Task { .. } => {
                    self.workflow_task_desc_editor_surface_inner(ui, true)
                }
                WorkflowSelectionTarget::WorkspaceRoot { .. }
                | WorkflowSelectionTarget::Project { .. } => self.nmk_document_preview(ui, target),
                WorkflowSelectionTarget::Step { .. } => {}
            }
        }
        if let Some(target) = step_target
            && self
                .common
                .workspace
                .slots
                .get(index)
                .map(|slot| &slot.workflow)
                .and_then(|state| state.editor.as_ref())
                .is_some_and(|editor| editor.target == target)
        {
            let preview = self.common.workspace.slots[index]
                .workflow
                .preview_fragments;
            ui.horizontal(|ui| {
                let language = self.common.app_language;
                let toggle = if preview { "Edit" } else { "Preview" };
                if secondary_action(ui, i18n::text(language, toggle)).clicked() {
                    self.queue_app_event(AppEvent::InputUiCommand(
                        UiCommand::ToggleMarkdownEditorPreview,
                    ));
                }
                if primary_action(ui, i18n::text(language, "Save")).clicked() {
                    self.queue_app_event(AppEvent::InputUiCommand(UiCommand::SaveDocument));
                }
            });
            self.workflow_step_editor_surface_inner(ui, true);
        }
        if let Some(action) = pause_action {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.clone(), action),
            )));
        }
        if let Some((id, action)) = node_action {
            self.nmk_terminal_action(ui.ctx(), &path, &id, action);
        }
        if open_overview {
            use gsdv_core::workspace::controller::OverviewEvent;
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::NmkOverview(
                OverviewEvent::Open {
                    workspace: path.clone(),
                    panel: gsdv_core::nmk_overview::DEFAULT_PANEL.to_owned(),
                    reply: None,
                },
            )));
        }
    }
}

/// Show a Git entry failure in the workspace dialog stack, e.g. missing executable.
fn nmk_entry_error_layer(message: String) -> AppLayer {
    AppLayer::App(AppDialog::Message {
        title: "NMK".into(),
        message,
    })
}

impl GsdvGuiApp {
    /// Apply a shared request in the workspace event drain, for example a Git version failure.
    pub(super) fn apply_nmk_presentation(&mut self, ctx: &FrontendWake, event: Presentation) {
        match event {
            Presentation::Repaint => self.mark_render_dirty(),
            Presentation::Toast(message, level) => self.push_toast(message, level),
            Presentation::Steps(outcome) => {
                self.push_toast(outcome.message(self.common.app_language), outcome.level())
            }
            Presentation::EngineUnavailable(path, problem) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let message = problem.message(self.common.app_language);
                self.push_toast(format!("NMK · {name}: {message}"), ToastLevel::Error);
            }
            Presentation::EntryError(path, problem) => {
                let message = problem.message(self.common.app_language);
                if self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .any(|w| w.path == path)
                {
                    self.common.overlays.push(ScopedLayer {
                        owner: Some(path),
                        layer: nmk_entry_error_layer(message),
                    });
                }
            }
            Presentation::Models(path) => {
                if let Some(ws) = self.current_workspace().filter(|ws| ws.path == path) {
                    self.set_active_app_dialog(Some(AppDialog::NmkWorkspaceModels {
                        path,
                        models: ws.nmk.models.clone(),
                        defaults: self.common.workspace.nmk_defaults.clone(),
                        column_text: String::new(),
                    }));
                }
            }
            Presentation::Refresh(path) => {
                if let Some(i) = self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .position(|w| w.path == path)
                {
                    self.request_workflow_tree_refresh(ctx, i);
                }
            }
            Presentation::Rescan(path) => {
                if let Some(i) = self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .position(|w| w.path == path)
                {
                    self.request_workflow_tree_refresh_with_scan(ctx, i, true);
                }
            }
            Presentation::CheckFiles(path) => {
                if let Some(ws) = self.common.workspace.slot_index_by_path(&path) {
                    let ws = self.common.workspace.slots[ws].id;
                    self.check_files(ctx, ws, FileCheckMode::Stat);
                }
            }
            Presentation::Resume(path, selected) => {
                let i = self.active_workspace();
                if self
                    .common
                    .workspace
                    .slots
                    .get(i)
                    .map(|slot| &slot.data)
                    .is_some_and(|w| w.path == path && w.nmk.mode.is_nmk())
                {
                    self.enter_nmk_workspace();
                    if let Some(id) = selected {
                        match self.common.workspace.start_nmk_node(i, &id) {
                            Ok(()) => {
                                self.common.workspace.slots[i]
                                    .nmk
                                    .get_or_insert_default()
                                    .selected = Some(id)
                            }
                            Err(err) => self.push_toast(err, ToastLevel::Error),
                        }
                    }
                }
            }
        }
    }
}
