//! The N:M:K view while it is rebuilt for v2: the agents of the workspace's ledger (each NS's
//! main dialogue, N and M) as a list, and the open agent's terminal under it.
use super::*;

impl GsdvGuiApp {
    /// Present the agent list and the open agent's terminal, e.g. clicking "m1 · M" starts or
    /// resumes m1 and shows its conversation.
    pub(super) fn nmk_surface(&mut self, ui: &mut Ui) {
        let index = self.ctl.active_workspace();
        let path = self.ctl.workspace.slots[index].data.path.clone();
        let language = self.ctl.app_language;
        if let Some(error) = self
            .ctl
            .workspace
            .slots
            .get(index)
            .and_then(|slot| slot.workflow.load_error.as_ref())
        {
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, error);
        }
        let selected = self
            .ctl
            .workspace
            .nmk_view(&path)
            .and_then(|view| view.center.agent().map(str::to_owned));
        let rows = self.ctl.workspace.nmk_agent_rows(&path);
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            for row in &rows {
                let marker = if row.busy {
                    "◐"
                } else if row.running {
                    "●"
                } else {
                    "○"
                };
                let label = format!(
                    "{marker} {} · {} · {} [{}]",
                    row.id,
                    row.role.title(),
                    row.label,
                    row.ns
                );
                let chosen = selected.as_deref() == Some(row.id.as_str());
                if ui.selectable_label(chosen, label).clicked() {
                    open = Some(row.id.clone());
                }
            }
        });
        if let Some(id) = open {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Action(path.clone(), gsdv_core::nmk_view::NmkAction::OpenAgent(id)),
            )));
        }
        let Some(id) = selected else {
            ui.centered_and_justified(|ui| {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Secondary,
                    i18n::text(language, "Click an agent to open it"),
                )
            });
            return;
        };
        // 打开的 agent 终端下方只有一行快捷回复；终端还没起来时变暗。
        let replies = self.ctl.runtime_settings.agent_quick_replies.clone();
        let enabled = self.ctl.workspace.nmk_host(&path, &id).is_some();
        let ((), reply) =
            super::app_terminal_ui::with_agent_quick_reply_row(ui, &replies, enabled, |ui| {
                self.nmk_terminal_surface(ui, &path, &id)
            });
        if let Some(reply) = reply {
            let kind = self
                .ctl
                .workspace
                .nmk_agent_kind(&self.ctl.workspace.slots[index].data, &id);
            self.queue_nmk_input(
                &path,
                &id,
                kind,
                gsdv_core::workspace::nmk::NmkInput::Reply(reply),
            );
        }
    }
}
