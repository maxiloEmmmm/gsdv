//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
use gsdv_core::nmk_canvas::NmkCanvasAction;
pub(super) use gsdv_core::workspace::nmk::WorkspaceNodes;
impl GsdvGuiApp {
    /// Present one conversation beside the graph, e.g. a selected M leaves the other agents unrendered.
    pub(super) fn nmk_surface(&mut self, ui: &mut Ui) {
        let index = self.ctl.active_workspace();
        let path = self.ctl.workspace.slots[index].data.path.clone();
        let selected = self
            .ctl
            .workspace
            .nmk_view(&path)
            .and_then(|view| view.selected.clone());
        let empty = WorkspaceNodes::default();
        let view = self.ctl.workspace.nmk_view(&path).unwrap_or(&empty);
        let workspace = &self.ctl.workspace.slots[index].data;
        if let Some(error) = self
            .ctl
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .and_then(|s| s.load_error.as_ref())
        {
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, error);
        }
        // 不致命的加载提示（顶层规格不参与 NMK、规格分支不可用的仓库等）。
        if let Some(slot) = self.ctl.workspace.slots.get(index) {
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
        let mut open_reply = None;
        let language = self.ctl.app_language;
        // Ks waiting for a free worktree with their place in the queue, held Ks that gave their
        // tree up (O-47), or held Ks whose hold names a change or decision (O-53).
        let waits: std::collections::BTreeMap<&str, String> = workspace
            .nmk
            .workers
            .keys()
            .filter_map(|id| {
                let status = self.ctl.workspace.nmk_wait_status(&path, id)?;
                Some((id.as_str(), status))
            })
            .collect();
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
                language: self.ctl.app_language,
                workspace: &path,
                ledger_rev: self.ctl.workspace.ledger_rev,
            },
            &mut open_reply,
            |id| {
                crate::nmk_canvas::NodeActivity::of(
                    self.ctl.workspace.nmk_node_busy(&path, id),
                    self.ctl.workspace.nmk_node_attention(&path, id),
                    waits.get(id).map(String::as_str),
                    self.ctl.workspace.nmk_undelivered(&path, id).is_some(),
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
            // The user's words about a node (「改」) go to its owner N, whose conversation then
            // opens in the center like the node's `>_`.
            let then = match &action {
                NmkCanvasAction::Tell { node, .. } => Some(NmkCanvasAction::Select(node.clone())),
                _ => None,
            };
            for action in std::iter::once(action).chain(then) {
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                    RuntimeEvent::Canvas(path.clone(), action),
                )));
            }
        }
        let owner = self
            .ctl
            .workspace
            .nmk_view(&path)
            .and_then(|v| v.workflow_node.clone())
            .or_else(|| {
                self.ctl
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
                    i18n::text(self.ctl.app_language, "Agent"),
                )
                .clicked()
            {
                tab_action = selected.clone().or(owner).map(NmkCanvasAction::Select);
            }
        });
        if let Some(action) = tab_action {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.clone(), action),
            )));
        }
        if let Some(id) = selected.as_deref() {
            // 打开的 N/M/K 终端下方只有一行快捷回复；终端还没起来时变暗。
            let replies = self.ctl.runtime_settings.agent_quick_replies.clone();
            let enabled = self.ctl.workspace.nmk_host(&path, id).is_some();
            let ((), reply) =
                super::app_terminal_ui::with_agent_quick_reply_row(ui, &replies, enabled, |ui| {
                    self.nmk_terminal_surface(ui, &path, id)
                });
            if let Some(reply) = reply {
                let kind = self
                    .ctl
                    .workspace
                    .nmk_agent_kind(&self.ctl.workspace.slots[index].data, id);
                self.queue_nmk_input(
                    &path,
                    id,
                    kind,
                    gsdv_core::workspace::nmk::NmkInput::Reply(reply),
                );
            }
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
            crate::nmk_canvas::workspace_summary(ui, graph, self.ctl.app_language);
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
                .ctl
                .workspace
                .slots
                .get(index)
                .map(|slot| &slot.workflow)
                .and_then(|state| state.editor.as_ref())
                .is_some_and(|editor| editor.target == target)
        {
            let preview = self.ctl.workspace.slots[index].workflow.preview_fragments;
            ui.horizontal(|ui| {
                let language = self.ctl.app_language;
                let toggle = if preview { "Edit" } else { "Preview" };
                if secondary_action(ui, i18n::text(language, toggle)).clicked() {
                    self.queue_frontend_event(AppEvent::InputUiCommand(
                        UiCommand::ToggleMarkdownEditorPreview,
                    ));
                }
                if primary_action(ui, i18n::text(language, "Save")).clicked() {
                    self.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::SaveDocument));
                }
            });
            self.workflow_step_editor_surface_inner(ui, true);
        }
        if let Some(action) = pause_action {
            self.apply_nmk_pause_menu(&path, action);
        }
        if let Some((id, action)) = node_action {
            self.nmk_terminal_action(ui.ctx(), &path, &id, action);
        }
        if let Some(item) = open_reply {
            // One path for every reply-list row: its N comes to the center and the item (a
            // feed row's diff, read from now on, or the N's questions) to the right Live Panel.
            use gsdv_core::workspace::controller::ReplyPanelEvent;
            let select = NmkCanvasAction::Select(item.n().to_owned());
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.clone(), select),
            )));
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::NmkReplyPanel(
                ReplyPanelEvent::Open {
                    workspace: path.clone(),
                    item,
                },
            )));
        }
        if open_overview {
            use gsdv_core::workspace::controller::OverviewEvent;
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::NmkOverview(
                OverviewEvent::Open {
                    workspace: path.clone(),
                    panel: gsdv_core::nmk_overview::DEFAULT_PANEL.to_owned(),
                    reply: None,
                },
            )));
        }
    }
}
