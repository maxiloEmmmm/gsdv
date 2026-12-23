//! The menu of the desktop NMK view: a right click anywhere in it. What it holds is core's
//! ([`NmkView::menu`]); an open terminal adds the quick replies in front and 「Close」 behind.
use super::app_nmk_side::Hit;
use super::*;
use gsdv_core::nmk_view::NmkView;
use gsdv_core::workspace::nmk::NmkInput;

/// Width of the menu in points: its separators would take all there is.
const WIDTH: f32 = 220.0;

/// What the menu was opened on, e.g. m1's row; the default is anywhere without an agent.
#[derive(Default)]
pub(super) struct MenuOn {
    /// The agent, e.g. Some("m1").
    agent: Option<String>,
    /// It was opened over the agent's open terminal.
    terminal: bool,
}

impl GsdvGuiApp {
    /// Open the menu when `view` was right clicked, and paint it while it is open; an entry goes to
    /// `hit`, which holds [`Hit::Menu`] when the click was on an agent's row. `center` is where
    /// the center stands. Example: a right click on m1's row -> "Restart", …, ─, "Overview",
    /// "Role settings", "New NS", "Pause workspace".
    pub(super) fn nmk_menu(
        &mut self,
        ui: &Ui,
        (view, center): (&egui::Response, Rect),
        path: &Path,
        model: &NmkView,
        hit: &mut Option<Hit>,
    ) {
        let open = view.contains_pointer() && ui.input(|input| input.pointer.secondary_clicked());
        if open {
            let terminal = model.center.agent().filter(|_| {
                let at = ui.input(|input| input.pointer.interact_pos());
                at.is_some_and(|at| center.contains(at))
            });
            let agent = match (terminal, hit.take()) {
                (Some(id), _) => Some(id.to_owned()),
                (None, Some(Hit::Menu(id))) => Some(id),
                _ => None,
            };
            self.nmk.menu = MenuOn {
                agent,
                terminal: terminal.is_some(),
            };
        }
        let language = self.ctl.app_language;
        let MenuOn { agent, terminal } = &self.nmk.menu;
        let replies = &self.ctl.runtime_settings.agent_quick_replies;
        let running = agent
            .as_deref()
            .filter(|id| *terminal && self.ctl.workspace.nmk_host(path, id).is_some());
        let mut reply = None;
        egui_antd::context_menu_over(ui, view, open, |ui| {
            ui.set_width(WIDTH);
            if let Some(id) = running.filter(|_| !replies.is_empty()) {
                let picked = super::app_terminal_ui::agent_quick_reply_menu(ui, replies);
                reply = picked.map(|text| (id.to_owned(), text.to_owned()));
                egui_antd::divider(ui, None);
            }
            for (at, group) in model
                .menu(agent.as_deref(), language)
                .into_iter()
                .enumerate()
            {
                if at > 0 {
                    egui_antd::divider(ui, None);
                }
                for entry in group {
                    if egui_antd::menu_action(ui, entry.label).clicked() {
                        *hit = Some(Hit::Op(entry));
                        ui.close();
                    }
                }
            }
            if *terminal {
                egui_antd::divider(ui, None);
                if egui_antd::menu_action(ui, i18n::text(language, "Close")).clicked() {
                    *hit = Some(Hit::CloseCenter);
                    ui.close();
                }
            }
        });
        if let Some((id, text)) = reply {
            let kind = self.nmk_kind(&id);
            self.queue_nmk_input(path, &id, kind, NmkInput::Reply(text));
        }
    }
}
