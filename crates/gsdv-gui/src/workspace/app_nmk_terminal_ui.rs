//! The open NMK agent's terminal in the desktop view, with quick replies, the agent's own menu
//! (restart, new session, stop) and Close in its menu.
use super::app_nmk_side::Hit;
use super::*;
use gsdv_core::nmk_view::NmkView;
use gsdv_core::workspace::nmk::NmkInput;

impl GsdvGuiApp {
    /// Render only the open agent's PTY; an entry of its menu goes to `hit`. Example: reopening
    /// m1 shows its own process.
    pub(super) fn nmk_terminal_surface(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        (model, id): (&NmkView, &str),
        hit: &mut Option<Hit>,
    ) {
        let language = self.ctl.app_language;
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
        // Keys reach the PTY only through the NMK input event.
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
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("nmk-terminal-status", id)),
                egui::Sense::click(),
            );
            let status = self
                .ctl
                .workspace
                .nmk_terminal_status(path, id)
                .unwrap_or_else(|| i18n::text(language, "Starting Agent terminal..."));
            ui.centered_and_justified(|ui| {
                egui_antd::typography(ui, egui_antd::TextKind::Secondary, status)
            });
            response
        };
        let mut quick_reply = None;
        let mut close = false;
        egui_antd::context_menu(ui, &response, |ui| {
            // 回复列表为空时不画回复，也不画分隔线。
            if output.is_some() && !self.ctl.runtime_settings.agent_quick_replies.is_empty() {
                quick_reply = super::app_terminal_ui::agent_quick_reply_menu(
                    ui,
                    &self.ctl.runtime_settings.agent_quick_replies,
                )
                .map(str::to_owned);
                egui_antd::divider(ui, None);
            }
            super::app_nmk_side::agent_menu(ui, model, id, language, hit);
            if egui_antd::menu_action(ui, i18n::text(language, "Close")).clicked() {
                close = true;
                ui.close();
            }
        });
        if let Some(reply) = quick_reply {
            self.queue_nmk_input(path, id, kind, NmkInput::Reply(reply));
        }
        if close {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Close(path.to_owned(), id.to_owned(), kind),
            )));
        }
        if let Some(output) = output
            && let Some(click) = output.output_click
        {
            self.handle_terminal_output_click(ui.ctx(), click, output.output_click_copy_only, None);
        }
    }

    /// Send user input to an agent through the NMK input event. Example: "继续\r" for n1.
    pub(super) fn queue_nmk_input(&self, path: &Path, id: &str, kind: AgentKind, input: NmkInput) {
        self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Input(path.to_owned(), id.to_owned(), kind, input),
        )));
    }
}
