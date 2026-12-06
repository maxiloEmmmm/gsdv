//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
use gsdv_core::nmk_model::NmkRole;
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
        let path = self.common.workspace.workspaces[index].path.clone();
        let selected = self
            .common
            .workspace
            .nmk_views
            .get(&path)
            .and_then(|view| view.selected.clone());
        if let Some(id) = selected.as_deref() {
            let side = (ui.available_width() * 0.38)
                .clamp(270.0, 460.0)
                .min(ui.available_width());
            Panel::right(("nmk-sidebar", &path))
                .exact_size(side)
                .show(ui, |ui| {
                    self.nmk_terminal_surface(ui, &path, id);
                });
        }
        let empty = WorkspaceNodes::default();
        let view = self.common.workspace.nmk_views.get(&path).unwrap_or(&empty);
        let workspace = &self.common.workspace.workspaces[index];
        if let Some(error) = self
            .common
            .workflow_states
            .get(index)
            .and_then(|s| s.load_error.as_ref())
        {
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, error);
        }
        let mut node_action = None;
        let mut pause_action = None;
        if let Some(action) = crate::nmk_canvas::show(
            ui,
            crate::nmk_canvas::DesktopView {
                cache: &view.canvas,
                state: &workspace.nmk,
                startup: view.startup.as_ref(),
                requirements: &view.requirements,
                expanded: &view.expanded,
                selected: selected.as_deref(),
                active_manager: view
                    .active_manager
                    .as_deref()
                    .unwrap_or(crate::workspace::nmk_model::FIRST_MANAGER),
                language: self.common.app_language,
            },
            |id| self.nmk_node_busy(&path, id),
            |ui, id| {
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
        if let Some(action) = pause_action {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.clone(), action),
            )));
        }
        if let Some((id, action)) = node_action {
            self.nmk_terminal_action(ui.ctx(), &path, &id, action);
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
    /// Whether the active route allows NMK managers to resume.
    pub(super) fn nmk_view_visible(&self) -> bool {
        true
    }
    /// Apply a shared request in the workspace event drain, for example a Git version failure.
    pub(super) fn apply_nmk_presentation(&mut self, ctx: &FrontendWake, event: Presentation) {
        match event {
            Presentation::Repaint => self.mark_render_dirty(),
            Presentation::Toast(message, color) => self.push_toast(
                message,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), color.a()),
            ),
            Presentation::EntryError(path, message) => {
                if self
                    .common
                    .workspace
                    .workspaces
                    .iter()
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
                    }));
                }
            }
            Presentation::Refresh(path) => {
                if let Some(i) = self
                    .common
                    .workspace
                    .workspaces
                    .iter()
                    .position(|w| w.path == path)
                {
                    self.request_workflow_tree_refresh(ctx, i);
                }
            }
            Presentation::Resume(path, selected) => {
                let i = self.active_workspace();
                if self
                    .common
                    .workspace
                    .workspaces
                    .get(i)
                    .is_some_and(|w| w.path == path && w.nmk.enabled)
                {
                    self.enter_nmk_workspace();
                    if let Some(id) = selected {
                        match self.common.workspace.start_nmk_node(i, &id) {
                            Ok(()) => {
                                self.common
                                    .workspace
                                    .nmk_views
                                    .entry(path)
                                    .or_default()
                                    .selected = Some(id)
                            }
                            Err(err) => self.push_toast(err, theme::danger()),
                        }
                    }
                }
            }
        }
    }
}
