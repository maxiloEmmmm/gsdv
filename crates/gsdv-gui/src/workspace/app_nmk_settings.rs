//! The NMK role settings dialog: a tab per NS and one for the global set behind them; in a tab the
//! CLI of the main dialogue / N and of M, then a section for Codex and one for Claude. Saving is [`NmkAction::SaveSettings`]; running
//! agents keep theirs, so the dialog lists those with their restart.
use super::app_dialogs::dialog_choice;
use super::*;
use egui_antd::{TextKind, typography};
use gsdv_core::nmk_model::{Effort, NmkModels, RoleSetting, SettingRole};
use gsdv_core::nmk_view::{AgentOp, NmkModelSettings, OpEntry, SettingsDue};

/// Column widths in points: role, model, effort, provider.
const COLUMNS: [f32; 4] = [150.0, 260.0, 170.0, 200.0];

/// Height of the footer under the scrolling table, in points.
const FOOTER: f32 = 72.0;

/// What a click in the dialog asks for.
pub(super) enum Outcome {
    /// Save the draft; the dialog stays, now listing who still runs with older settings.
    Save,
    /// Close without saving.
    Close,
    /// Bring a running agent in line, e.g. ("m1", Restart).
    Op(String, OpEntry),
}

/// One table cell of a fixed width. Example: cell(ui, 230.0, |ui| input) -> 230 points taken.
fn cell<R>(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let height = egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Middle);
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            content(ui)
        },
    )
    .inner
}

/// "Inherit (xhigh)": the choice that takes the next level's value.
fn inherit(language: AppLanguage, value: &str) -> String {
    i18n::text_with_arg(language, "Inherit ({value})", "{value}", value)
}

/// Pick a CLI or inherit `inherited`. Example: Claude picked -> Some(Claude).
fn cli_cell(
    ui: &mut Ui,
    id: (&str, usize),
    value: &mut Option<AgentKind>,
    inherited: AgentKind,
    language: AppLanguage,
) {
    let first = inherit(language, inherited.title());
    let kinds = AgentKind::all();
    let labels: Vec<&str> = std::iter::once(first.as_str())
        .chain(kinds.iter().map(|kind| kind.title()))
        .collect();
    let current = value.map_or(first.as_str(), |kind| kind.title());
    if let Some(choice) = dialog_choice(ui, id, "CLI", current, &labels) {
        *value = choice.checked_sub(1).map(|at| kinds[at]);
    }
}

/// The heading row of a CLI section, e.g. "", "Model", "Effort", "Provider".
fn heading(ui: &mut Ui, language: AppLanguage) {
    ui.horizontal(|ui| {
        for (width, name) in COLUMNS.into_iter().zip(["", "Model", "Effort", "Provider"]) {
            cell(ui, width, |ui| {
                typography(ui, TextKind::Secondary, i18n::text(language, name));
            });
        }
    });
}

/// Model, effort and provider of one role on one CLI, showing what an empty value inherits from
/// `below`. Example: (M, Codex) all empty -> placeholder "gpt-6.2-astra", "Inherit (xhigh)",
/// placeholder "frank".
fn cli_row(
    ui: &mut Ui,
    (role, kind): (SettingRole, AgentKind),
    own: &mut RoleSetting,
    below: &NmkModels,
    profiles: &[String],
    language: AppLanguage,
) {
    let at = role as usize;
    let (effort_id, provider_id) = match kind {
        AgentKind::Codex => ("nmk-codex-effort", "nmk-codex-provider"),
        AgentKind::Claude => ("nmk-claude-effort", "nmk-claude-provider"),
    };
    let model = own.models.get_mut(kind);
    ui.horizontal(|ui| {
        cell(ui, COLUMNS[0], |ui| {
            typography(ui, TextKind::Body, i18n::text(language, role.title()));
        });
        cell(ui, COLUMNS[1], |ui| {
            ui.add(
                egui_antd::Input::new(&mut model.model)
                    .placeholder(below.model(role, kind, below))
                    .width(COLUMNS[1] - 8.0),
            );
        });
        cell(ui, COLUMNS[2], |ui| {
            let first = inherit(language, below.effort(role, kind, below).as_str());
            let levels = Effort::levels(kind);
            let labels: Vec<&str> = std::iter::once(first.as_str())
                .chain(levels.iter().map(|level| level.as_str()))
                .collect();
            let current = model.effort.map_or(first.as_str(), |level| level.as_str());
            let label = i18n::text(language, "Effort");
            if let Some(choice) = dialog_choice(ui, (effort_id, at), label, current, &labels) {
                model.effort = choice.checked_sub(1).map(|at| levels[at]);
            }
        });
        let inherited = below.provider(role, kind, below).unwrap_or_default();
        cell(ui, COLUMNS[3], |ui| match kind {
            AgentKind::Codex => {
                let hint = match inherited {
                    "" => i18n::text(language, "empty inherits"),
                    name => name,
                };
                ui.add(
                    egui_antd::Input::new(&mut own.provider)
                        .placeholder(hint)
                        .width(COLUMNS[3] - 8.0),
                );
            }
            AgentKind::Claude => {
                let first = match inherited {
                    "" => i18n::text(language, "Inherit").to_owned(),
                    name => inherit(language, name),
                };
                let labels: Vec<&str> = std::iter::once(first.as_str())
                    .chain(profiles.iter().map(String::as_str))
                    .collect();
                let current = match own.claude_provider.as_str() {
                    "" => first.as_str(),
                    name => name,
                };
                let label = i18n::text(language, "Claude provider");
                if let Some(choice) = dialog_choice(ui, (provider_id, at), label, current, &labels)
                {
                    let picked = choice.checked_sub(1).map(|at| profiles[at].clone());
                    own.claude_provider = picked.unwrap_or_default();
                }
            }
        });
    });
}

impl GsdvGuiApp {
    /// Edit `settings` of the workspace at `workspace`, showing the set of `ns` (None: the global
    /// one), and report a button. Example: tab Main, M's CLI on Claude, 「Save」 -> Some(Save).
    pub(super) fn nmk_settings_form(
        &mut self,
        ui: &mut Ui,
        workspace: &Path,
        settings: &mut NmkModelSettings,
        ns: &mut Option<String>,
    ) -> Option<Outcome> {
        let language = self.ctl.app_language;
        let tr = |source: &'static str| i18n::text(language, source);
        let index = self.ctl.workspace.slot_index_by_path(workspace)?;
        let agent_kind = self.ctl.workspace.slots[index].data.agent_kind;
        let mut tabs: Vec<(Option<String>, String)> = self
            .ctl
            .workspace
            .nmk_view_model(workspace)
            .map(|model| {
                let row =
                    |ns: &gsdv_core::nmk_view::NsView| (Some(ns.id.clone()), ns.label.clone());
                model.ns.iter().map(row).collect()
            })
            .unwrap_or_default();
        tabs.push((None, tr("Global defaults").to_owned()));
        let labels: Vec<&str> = tabs.iter().map(|(_, label)| label.as_str()).collect();
        let mut shown = tabs
            .iter()
            .position(|(id, _)| id == ns)
            .unwrap_or(labels.len() - 1);
        let mut outcome = None;
        egui_antd::AntScrollArea::vertical()
            .id_salt("nmk-settings")
            .max_height((ui.available_height() - FOOTER).max(120.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // First, so it is in view right after saving.
                self.due_rows(ui, workspace, &mut outcome);
                egui_antd::segmented(ui, &labels, &mut shown);
                *ns = tabs[shown].0.clone();
                // The global set inherits what gsdv has built in.
                let below = match ns {
                    Some(_) => settings.global.clone(),
                    None => NmkModels::default(),
                };
                let set = settings.set_mut(ns.as_deref());
                ui.add_space(12.0);
                typography(ui, TextKind::Strong, "CLI");
                for role in SettingRole::ALL {
                    ui.horizontal(|ui| {
                        cell(ui, COLUMNS[0], |ui| {
                            typography(ui, TextKind::Body, tr(role.title()));
                        });
                        cell(ui, COLUMNS[1], |ui| {
                            let inherited = below.agent(role, &below).unwrap_or(agent_kind);
                            let value = &mut set.role_mut(role).agent;
                            cli_cell(ui, ("nmk-cli", role as usize), value, inherited, language);
                        });
                    });
                }
                for kind in AgentKind::all() {
                    ui.add_space(16.0);
                    typography(ui, TextKind::Strong, kind.title());
                    heading(ui, language);
                    for role in SettingRole::ALL {
                        let profiles = &self.ctl.claude_provider_names;
                        cli_row(
                            ui,
                            (role, kind),
                            set.role_mut(role),
                            &below,
                            profiles,
                            language,
                        );
                    }
                }
            });
        ui.add_space(8.0);
        typography(
            ui,
            TextKind::Secondary,
            tr("Applies at each agent's next start; saving stops nothing"),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_action(ui, tr("Save")).clicked() {
                outcome = Some(Outcome::Save);
            }
            if secondary_action(ui, tr("Close")).clicked() {
                outcome = Some(Outcome::Close);
            }
        });
        outcome
    }

    /// The running agents that do not match the saved settings, each with the button that brings
    /// it in line. Example: m1 after M's model was saved -> "m1: Restart to apply the settings
    /// [Restart]".
    fn due_rows(&mut self, ui: &mut Ui, workspace: &Path, outcome: &mut Option<Outcome>) {
        let language = self.ctl.app_language;
        let Some(model) = self.ctl.workspace.nmk_view_model(workspace) else {
            return;
        };
        if model.due.is_empty() {
            return;
        }
        typography(
            ui,
            TextKind::Strong,
            i18n::text(language, "Still running with older settings"),
        );
        for (id, due) in &model.due {
            let op = match due {
                SettingsDue::Restart => AgentOp::Restart,
                SettingsDue::NewSession => AgentOp::NewSession,
            };
            let ops = model.agent_ops(id, language);
            let Some(entry) = ops.into_iter().find(|entry| entry.op == op) else {
                continue;
            };
            ui.horizontal(|ui| {
                let text = format!("{id}: {}", due.text(language));
                typography(ui, TextKind::Warning, text);
                if secondary_action(ui, entry.label).clicked() {
                    *outcome = Some(Outcome::Op(id.clone(), entry));
                }
            });
        }
        ui.add_space(12.0);
    }
}
