//! Selected NMK node rendered through the desktop Agent terminal and its context menu.
use super::*;
use crate::gui::nmk_model::NmkAgentAction;

/// Editable fields from the shared Agent menu. Example: Set model -> a single model name.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum NmkField {
    /// Provider model identifier.
    Model,
    /// Codex provider for the addressed Agent.
    ModelProvider,
    /// Process working directory.
    WorkDir,
    /// Directory used for opening code references.
    HelixDir,
    /// User-visible name of a manager or worker.
    Name,
    /// Restart from the saved session or start fresh.
    Restart,
}

impl NmkField {
    /// Choose the ordinary dialog title. Example: Model -> Agent model.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Model => "Agent model",
            Self::ModelProvider => "Agent model provider",
            Self::WorkDir => "Agent work-dir",
            Self::HelixDir => "Code work-dir",
            Self::Name => "Rename",
            Self::Restart => "Restart Agent",
        }
    }

    /// Convert the user's confirmed field to a workspace command. Example: blank Model -> inherit.
    pub(super) fn save(self, text: &str, resume: bool) -> NmkAgentAction {
        let value = text.trim();
        let optional = || (!value.is_empty()).then(|| value.to_owned());
        match self {
            Self::Model => NmkAgentAction::Model(optional()),
            Self::ModelProvider => NmkAgentAction::ModelProvider(optional()),
            Self::WorkDir => NmkAgentAction::WorkDir(optional().map(PathBuf::from)),
            Self::HelixDir => NmkAgentAction::HelixWorkDir(optional().map(PathBuf::from)),
            Self::Name => NmkAgentAction::Rename(value.to_owned()),
            Self::Restart => NmkAgentAction::Restart { resume },
        }
    }
}

impl GsdvGuiApp {
    /// Render only the selected node's PTY. Example: reopening k1 uses its own process and selection buffer.
    pub(super) fn nmk_terminal_surface(&mut self, ui: &mut Ui, path: &Path, id: &str) {
        let mut discard = None;
        if let Some(rows) = self
            .workspaces
            .iter()
            .find(|workspace| workspace.path == path)
            .and_then(|workspace| workspace.nmk.drafts.get(id))
            .filter(|rows| !rows.is_empty())
        {
            ui.collapsing(
                format!("待发出 · 输入 done 发出 {} 项", rows.len()),
                |ui| {
                    for draft in rows {
                        ui.horizontal(|ui| {
                            if ui.small_button("×").on_hover_text("放弃待发出项").clicked() {
                                discard = Some(draft.id());
                            }
                            ui.label(draft.label());
                        });
                    }
                },
            );
        }
        if let Some(draft) = discard {
            self.queue_app_event(AppEvent::NmkDiscardDraft(
                path.to_owned(),
                id.to_owned(),
                draft,
            ));
        }
        let theme = self.theme_mode;
        let font = terminal_font_size_for_kind(&self.font_settings, TerminalSurfaceKind::Agent);
        let accept_input =
            self.center_surface_accepts_keyboard_input() && !egui::Popup::is_any_open(ui.ctx());
        let language = self.app_language;
        let output = self.nmk_host_mut(path, id).and_then(|host| {
            host.ui(
                ui,
                theme,
                font,
                false,
                accept_input,
                accept_input,
                TerminalInputShortcutScope::AgentSurface,
            )
        });
        let response = if let Some(output) = &output {
            output.response.clone()
        } else {
            let rect = ui.available_rect_before_wrap();
            let status = self
                .nmk_terminal_status(path, id)
                .unwrap_or_else(|| i18n::text(language, "Starting Agent terminal..."));
            ui.centered_and_justified(|ui| {
                egui_antd::typography(ui, egui_antd::TextKind::Secondary, status)
            });
            ui.interact(
                rect,
                ui.make_persistent_id(("nmk-terminal-status", id)),
                egui::Sense::click(),
            )
        };
        let workspace = &self.workspaces[self.active_workspace()];

        let state = &workspace.nmk;
        let kind = state.provider(id, workspace.agent_kind);
        let config = state.agent_config(id);
        let mut slot_action = None;
        let mut pause_action = None;
        let mut quick_reply = None;
        let mut close = false;
        egui_antd::context_menu(ui, &response, |ui| {
            if output.is_some() {
                quick_reply = super::app_terminal_ui::agent_quick_reply_menu(
                    ui,
                    &self.runtime_settings.agent_custom_quick_replies,
                )
                .map(str::to_owned);
                egui_antd::divider(ui, None);
            }
            slot_action = self.nmk_node_agent_menu(ui, id);
            pause_action = self.nmk_pause_menu(ui);
            if egui_antd::menu_action(ui, i18n::text(language, "Close")).clicked() {
                close = true;
                ui.close();
            }
        });
        if let Some(action) = pause_action {
            self.queue_app_event(AppEvent::NmkCanvas(path.to_owned(), action));
        }
        let helix_dir = config.helix_work_dir.clone();
        if let Some(reply) = quick_reply
            && let Some(host) = self.nmk_host_mut(path, id)
        {
            host.paste_text(&reply);
            host.submit_current_input();
        }
        if let Some(action) = slot_action {
            self.nmk_terminal_action(ui.ctx(), path, id, action);
        }
        if close {
            self.queue_app_event(AppEvent::NmkClose(path.to_owned(), id.to_owned(), kind));
        }
        if let Some(output) = output
            && let Some(click) = output.output_click
        {
            self.handle_terminal_output_click(
                ui.ctx(),
                click,
                output.output_click_copy_only,
                helix_dir,
            );
        }
    }

    /// Draw Agent settings for the addressed graph node. Example: right-click an unopened K to configure it.
    pub(super) fn nmk_node_agent_menu(&self, ui: &mut Ui, id: &str) -> Option<AgentTabAction> {
        let index = self.active_workspace();
        let workspace = &self.workspaces[index];
        let state = &workspace.nmk;
        let config = state.agent_config(id);
        let kind = state.provider(id, workspace.agent_kind);
        let language = self.app_language;
        let inherited = self.nmk_inherited_provider(workspace, AgentKind::Codex);
        let provider = state.agent_codex_model_provider(id, inherited.as_deref());
        let mut action = None;
        let name = state
            .managers
            .get(id)
            .map(String::as_str)
            .or_else(|| state.workers.get(id).map(|w| w.label.as_str()));
        agent_slot_context_menu(
            ui,
            AgentSlotId::Subagent(id.to_owned()),
            !self.nmk_host_running(index, id),
            kind,
            Some(state.agent_model(id, kind)),
            provider.as_deref(),
            Some("high"),
            (kind == AgentKind::Codex).then_some(true),
            config.work_dir.as_deref(),
            config.helix_work_dir.as_deref(),
            name,
            state.session(id, kind),
            None,
            false,
            true,
            &mut action,
            language,
        );
        action
    }

    /// Workspace-wide pause or resume, appended to every node menu.
    /// Example: running -> "Pause workspace"; paused -> "Resume workspace" (confirms recovery).
    pub(super) fn nmk_pause_menu(
        &self,
        ui: &mut Ui,
    ) -> Option<crate::gui::nmk_canvas::NmkCanvasAction> {
        use crate::gui::nmk_canvas::NmkCanvasAction;
        let state = &self.workspaces[self.active_workspace()].nmk;
        let (label, action) = match &state.environment_pause {
            Some(pause) => (
                "Resume workspace",
                NmkCanvasAction::ResumeEnvironment(pause.manager.clone()),
            ),
            None => ("Pause workspace", NmkCanvasAction::PauseWorkspace),
        };
        egui_antd::divider(ui, None);
        if egui_antd::menu_action(ui, i18n::text(self.app_language, label)).clicked() {
            ui.close();
            return Some(action);
        }
        None
    }

    /// Translate a shared context-menu choice. Example: changing K2's provider opens its input.
    pub(super) fn nmk_terminal_action(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        id: &str,
        action: AgentTabAction,
    ) {
        use AgentTabAction as A;
        let edit = |field, value| AppDialog::NmkAgentSetting {
            path: path.to_owned(),
            id: id.to_owned(),
            field,
            value,
        };
        let command = match action {
            A::Start(_) => NmkAgentAction::Start,
            A::Stop(_) => NmkAgentAction::Stop,
            A::Switch { next_kind, .. } => NmkAgentAction::Switch(next_kind),
            A::CopySessionId(session) => {
                ctx.copy_text(session);
                return;
            }
            other => {
                let dialog = match other {
                    A::Restart(_) => edit(NmkField::Restart, String::new()),
                    A::SetModel { model, .. } => edit(NmkField::Model, model),
                    A::SetModelProvider { model_provider, .. } => {
                        edit(NmkField::ModelProvider, model_provider)
                    }
                    A::SetWorkDir { work_dir, .. } => edit(NmkField::WorkDir, work_dir),
                    A::SetHelixWorkDir { work_dir, .. } => edit(NmkField::HelixDir, work_dir),
                    A::RenameSubagent { name, .. } => edit(NmkField::Name, name),
                    _ => return,
                };
                self.set_active_app_dialog(Some(dialog));
                return;
            }
        };
        self.queue_app_event(AppEvent::NmkAgentAction(
            path.to_owned(),
            id.to_owned(),
            command,
        ));
    }
}
