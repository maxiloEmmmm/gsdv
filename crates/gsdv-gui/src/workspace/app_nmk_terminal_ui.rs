//! Selected NMK node rendered through the desktop Agent terminal and its context menu.
use super::*;
use crate::nmk_canvas::kind_word;
use crate::workspace::nmk_model::NmkAgentAction;
use gsdv_core::workspace::nmk::NmkInput;

impl GsdvGuiApp {
    /// Render only the selected node's PTY. Example: reopening k1 uses its own process and selection buffer.
    pub(super) fn nmk_terminal_surface(&mut self, ui: &mut Ui, path: &Path, id: &str) {
        let language = self.ctl.app_language;
        self.nmk_provider_retry_banner(ui, path, id);
        let mut discard = None;
        let mut open = None;
        // Every draft, numbered in the order the next `done` runs them: its title (action and
        // receiver), the N's words for the user and where it comes from; clicking the title
        // opens the drafts Live Panel with the whole text. Handoffs awaiting `done` come first.
        if let Some((index, state)) = self
            .ctl
            .workspace
            .slots
            .iter()
            .position(|slot| slot.data.path == path)
            .map(|index| (index, &self.ctl.workspace.slots[index].data.nmk))
        {
            let nodes = self.ctl.workspace.nmk_requirements(index);
            for item in gsdv_core::nmk_replies::awaiting_user_of(state, id) {
                if matches!(item, gsdv_core::nmk_replies::AwaitingItem::Handoff(..)) {
                    let line = item.reply_line(language, state, nodes);
                    ui.label(kind_word::job(ui, egui::TextStyle::Body, "", &line, ""));
                }
            }
            let rows = gsdv_core::nmk_replies::drafts_of(state, id);
            if !rows.is_empty() {
                let heading = gsdv_core::nmk_replies::pending_heading(rows.len(), language);
                egui::CollapsingHeader::new(kind_word::job(
                    ui,
                    egui::TextStyle::Button,
                    "",
                    &heading,
                    "",
                ))
                .default_open(true)
                .show(ui, |ui| {
                    for (number, draft) in rows.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text(i18n::text(language, "Discard pending item"))
                                .clicked()
                            {
                                discard = Some(draft.id);
                            }
                            // An amend a delivery overtook is marked 「已过时」 (O-48).
                            let title = format!("{}. {}", number + 1, draft.title(state, nodes));
                            if ui
                                .link(title)
                                .on_hover_text(i18n::text(language, "Open in the drafts panel"))
                                .clicked()
                            {
                                open = Some(draft.id);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            let text = format!("给你：{}", draft.for_user_text());
                            if draft.for_user.is_some() {
                                ui.label(text);
                            } else {
                                ui.weak(text);
                            }
                        });
                        if let Some(origin) = draft.action.origin(state, nodes) {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.weak(format!("↳ {origin}"));
                            });
                        }
                    }
                });
            }
        }
        if let Some(draft) = discard {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::DiscardDraft(path.to_owned(), id.to_owned(), draft),
            )));
        }
        if let Some(draft) = open {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::NmkDrafts(
                gsdv_core::workspace::controller::DraftsPanelEvent::Open {
                    workspace: path.to_owned(),
                    n: id.to_owned(),
                    draft,
                },
            )));
        }
        // The holds awaiting the user in this N: [Continue] redoes the held action once.
        let mut resume = None;
        if let Some(workspace) = self
            .ctl
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .find(|workspace| workspace.path == path)
        {
            let blocks = gsdv_core::nmk_replies::holds_of(&workspace.nmk, id);
            if !blocks.is_empty() {
                let heading = gsdv_core::nmk_replies::holds_heading(blocks.len(), language);
                egui::CollapsingHeader::new(kind_word::job(
                    ui,
                    egui::TextStyle::Button,
                    "",
                    &heading,
                    "",
                ))
                .default_open(true)
                .show(ui, |ui| {
                    for (change, block) in &blocks {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(i18n::text(language, "Continue"))
                                .on_hover_text(i18n::text(
                                    language,
                                    "Retry the blocked action once",
                                ))
                                .clicked()
                            {
                                resume = Some((change.to_string(), block.id));
                            }
                            ui.label(block.label(change, &workspace.nmk));
                        });
                    }
                });
            }
        }
        if let Some((change, block)) = resume {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::ContinueBlock(path.to_owned(), change, block),
            )));
        }
        let theme = self.ctl.workspace.theme_mode;
        let font = terminal_font_size_for_kind(&self.font_settings, TerminalSurfaceKind::Agent);
        let accept_input =
            self.center_surface_accepts_keyboard_input() && !egui::Popup::is_any_open(ui.ctx());
        let mut output = self.ctl.workspace.nmk_host_mut(path, id).and_then(|host| {
            host.ui(
                ui,
                theme,
                font,
                accept_input,
                accept_input,
                TerminalInputShortcutScope::AgentSurface,
                InputRoute::Output,
            )
        });
        let kind = {
            let workspace = &self.ctl.workspace.slots[self.ctl.active_workspace()].data;
            self.ctl.workspace.nmk_agent_kind(workspace, id)
        };
        // Keys reach the PTY only through the NMK input event, which observes `done` and
        // the user's turn first.
        if let Some(bytes) = output
            .as_mut()
            .map(|output| std::mem::take(&mut output.input))
            && !bytes.is_empty()
        {
            self.queue_nmk_input(path, id, kind, NmkInput::Keys(bytes));
        }
        let response = if let Some(output) = &output {
            output.response.clone()
        } else {
            let rect = ui.available_rect_before_wrap();
            // Registered before the content, so a [Start agent] button drawn over it gets the
            // click while a right click anywhere still opens the menu.
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("nmk-terminal-status", id)),
                egui::Sense::click(),
            );
            let index = self.ctl.active_workspace();
            let stopped = self.ctl.workspace.slots[index]
                .data
                .nmk
                .agent_config(id)
                .stopped
                && !self.ctl.workspace.nmk_host_running(index, id);
            if stopped {
                // A node the user stopped says so and offers its start (O-52), as the
                // workspace Agent tab does.
                if super::app_terminal_ui::agent_stopped_panel(ui, language) {
                    self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                        RuntimeEvent::AgentAction(
                            path.to_owned(),
                            id.to_owned(),
                            NmkAgentAction::Start,
                        ),
                    )));
                }
            } else {
                let status = self
                    .ctl
                    .workspace
                    .nmk_terminal_status(path, id)
                    .unwrap_or_else(|| i18n::text(language, "Starting Agent terminal..."));
                ui.centered_and_justified(|ui| {
                    egui_antd::typography(ui, egui_antd::TextKind::Secondary, status)
                });
            }
            response
        };
        let workspace = &self.ctl.workspace.slots[self.ctl.active_workspace()].data;
        let config = workspace.nmk.agent_config(id);
        let mut slot_action = None;
        let mut pause_action = None;
        let mut quick_reply = None;
        let mut close = false;
        egui_antd::context_menu(ui, &response, |ui| {
            if output.is_some() {
                quick_reply = super::app_terminal_ui::agent_quick_reply_menu(
                    ui,
                    &self.ctl.runtime_settings.agent_custom_quick_replies,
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
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(path.to_owned(), action),
            )));
        }
        let helix_dir = config.helix_work_dir.clone();
        if let Some(reply) = quick_reply {
            self.queue_nmk_input(path, id, kind, NmkInput::Reply(reply));
        }
        if let Some(action) = slot_action {
            self.nmk_terminal_action(ui.ctx(), path, id, action);
        }
        if close {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Close(path.to_owned(), id.to_owned(), kind),
            )));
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

    /// Head the node's terminal with its provider failure while gsdv re-delivers after a backoff,
    /// the GUI counterpart of the TUI terminal title (O-21). Nothing is drawn after a fine turn.
    /// Example: k4 after a 429 -> warning banner "K4 · provider 繁忙，30 秒后重试（第 1 次）：…429…".
    fn nmk_provider_retry_banner(&self, ui: &mut Ui, path: &Path, id: &str) {
        let workspace = &self.ctl.workspace;
        let Some(status) = workspace.nmk_node_attention(path, id) else {
            return;
        };
        let name = workspace
            .slots
            .iter()
            .find(|slot| slot.data.path == path)
            .zip(workspace.nmk_view(path))
            .and_then(|(slot, view)| {
                view.canvas
                    .columns(&slot.data.nmk, &view.requirements, &view.facts)
                    .nodes
                    .iter()
                    .find(|node| node.id == id)
                    .map(|node| node.label.as_str())
            })
            .unwrap_or(id);
        egui_antd::alert_with(
            ui,
            &format!("{name} · {status}"),
            None,
            egui_antd::AlertOptions {
                status: egui_antd::Status::Warning,
                show_icon: true,
                banner: true,
                ..Default::default()
            },
            |_| (),
        );
    }

    /// Send user input to a node through the NMK input event. Example: `done\r` for an N.
    fn queue_nmk_input(&self, path: &Path, id: &str, kind: AgentKind, input: NmkInput) {
        self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Input(path.to_owned(), id.to_owned(), kind, input),
        )));
    }

    /// Draw Agent settings for the addressed graph node. Example: right-click an unopened K to configure it.
    pub(super) fn nmk_node_agent_menu(&self, ui: &mut Ui, id: &str) -> Option<AgentTabAction> {
        let index = self.ctl.active_workspace();
        let workspace = &self.ctl.workspace.slots[index].data;
        let state = &workspace.nmk;
        let config = state.agent_config(id);
        let kind = self.ctl.workspace.nmk_agent_kind(workspace, id);
        let language = self.ctl.app_language;
        let (_, effort) = self.ctl.workspace.nmk_model_effort(workspace, id, kind);
        let mut action = None;
        let name = state
            .managers
            .get(id)
            .map(String::as_str)
            .or_else(|| state.workers.get(id).map(|w| w.label.as_str()));
        agent_slot_context_menu(
            ui,
            AgentSlotId::Subagent(id.to_owned()),
            !self.ctl.workspace.nmk_host_running(index, id),
            kind,
            config.model_override(kind),
            config.provider_override(kind),
            Some(effort.as_str()),
            (kind == AgentKind::Codex).then_some(true),
            None,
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
    ) -> Option<crate::workspace::nmk_canvas::NmkCanvasAction> {
        use crate::workspace::nmk_canvas::NmkCanvasAction;
        let state = &self.ctl.workspace.slots[self.ctl.active_workspace()]
            .data
            .nmk;
        let (label, action) = match &state.environment_pause {
            Some(pause) => (
                "Resume workspace",
                NmkCanvasAction::ResumeEnvironment(pause.manager.clone()),
            ),
            None => ("Pause workspace", NmkCanvasAction::PauseWorkspace),
        };
        egui_antd::divider(ui, None);
        if egui_antd::menu_action(ui, i18n::text(self.ctl.app_language, label)).clicked() {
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
                    A::SetHelixWorkDir { work_dir, .. } => edit(NmkField::HelixDir, work_dir),
                    A::RenameSubagent { name, .. } => edit(NmkField::Name, name),
                    _ => return,
                };
                self.ctl.set_active_app_dialog(Some(dialog));
                return;
            }
        };
        self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::AgentAction(path.to_owned(), id.to_owned(), command),
        )));
    }
}

pub(super) use gsdv_core::workspace::nmk_field::*;
