//! The open NMK agent's terminal in the desktop view. Its right click is the view's
//! ([`app_nmk_menu`](super::app_nmk_menu)).
use super::*;
use gsdv_core::workspace::nmk::NmkInput;

impl GsdvGuiApp {
    /// Render only the open agent's PTY. Example: reopening m1 shows its own process.
    pub(super) fn nmk_terminal_surface(&mut self, ui: &mut Ui, path: &Path, id: &str) {
        let language = self.ctl.app_language;
        let theme = self.ctl.workspace.theme_mode;
        let font = terminal_font_size_for_kind(&self.font_settings, TerminalSurfaceKind::Agent);
        let accept_input =
            self.center_surface_accepts_keyboard_input() && !egui::Popup::is_any_open(ui.ctx());
        // The left part keeps the keyboard after a click there, until one on the terminal.
        let held = self.nmk.keys.held;
        let mut output = self.ctl.workspace.nmk_host_mut(path, id).and_then(|host| {
            host.ui(
                ui,
                theme,
                font,
                accept_input && !held,
                accept_input,
                TerminalInputShortcutScope::AgentSurface,
                InputRoute::Output,
            )
        });
        let kind = {
            let workspace = &self.ctl.workspace.slots[self.ctl.active_workspace()].data;
            self.ctl.workspace.nmk_agent_kind(workspace, id)
        };
        if let Some(output) = &output
            && output.response.contains_pointer()
            && ui.input(|input| input.pointer.primary_pressed())
        {
            self.nmk.keys.held = false;
        }
        // Keys reach the PTY only through the NMK input event.
        if let Some(bytes) = output
            .as_mut()
            .map(|output| std::mem::take(&mut output.input))
            && !bytes.is_empty()
        {
            self.queue_nmk_input(path, id, kind, NmkInput::Keys(bytes));
        }
        if output.is_none() {
            let status = self
                .ctl
                .workspace
                .nmk_terminal_status(path, id)
                .unwrap_or_else(|| i18n::text(language, "Starting Agent terminal..."));
            ui.centered_and_justified(|ui| {
                egui_antd::typography(ui, egui_antd::TextKind::Secondary, status)
            });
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
