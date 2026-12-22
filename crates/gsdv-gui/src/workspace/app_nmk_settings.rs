//! The NMK role settings dialog: one table with this workspace's CLI, model, effort and provider
//! per role, and the global defaults behind it. Saving is [`NmkAction::SaveSettings`]; running
//! agents keep theirs, so the dialog lists those with their restart.
use super::app_dialogs::dialog_choice;
use super::*;
use egui_antd::{TextKind, typography};
use gsdv_core::nmk_ledger::AgentRole;
use gsdv_core::nmk_model::{Effort, ModelSetting};
use gsdv_core::nmk_view::{AgentOp, NmkModelSettings, OpEntry, SettingsDue};

/// Column widths in points: role, CLI, model, effort, provider.
const COLUMNS: [f32; 5] = [120.0, 130.0, 230.0, 150.0, 170.0];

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

/// A role's name, e.g. Main -> "Main dialogue", M -> "M".
fn role_name(role: AgentRole, language: AppLanguage) -> &'static str {
    match role {
        AgentRole::Main => i18n::text(language, "Main dialogue"),
        _ => role.title(),
    }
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

/// Model and effort cells of one CLI, showing what an empty value inherits. Example: ("", None)
/// for Codex -> placeholder "gpt-6.2-astra", "Inherit (xhigh)".
fn model_cells(
    ui: &mut Ui,
    id: (&str, usize),
    value: &mut ModelSetting,
    kind: AgentKind,
    inherited: (&str, Effort),
    language: AppLanguage,
) {
    cell(ui, COLUMNS[2], |ui| {
        ui.add(
            egui_antd::Input::new(&mut value.model)
                .placeholder(inherited.0)
                .width(COLUMNS[2] - 8.0),
        );
    });
    cell(ui, COLUMNS[3], |ui| {
        let first = inherit(language, inherited.1.as_str());
        let levels = Effort::levels(kind);
        let labels: Vec<&str> = std::iter::once(first.as_str())
            .chain(levels.iter().map(|level| level.as_str()))
            .collect();
        let current = value.effort.map_or(first.as_str(), |level| level.as_str());
        let label = i18n::text(language, "Effort");
        if let Some(choice) = dialog_choice(ui, id, label, current, &labels) {
            value.effort = choice.checked_sub(1).map(|at| levels[at]);
        }
    });
}

/// The heading row, e.g. "", "CLI", "Model", "Effort", "Provider".
fn heading(ui: &mut Ui, language: AppLanguage) {
    ui.horizontal(|ui| {
        for (width, name) in COLUMNS
            .into_iter()
            .zip(["", "CLI", "Model", "Effort", "Provider"])
        {
            cell(ui, width, |ui| {
                typography(ui, TextKind::Secondary, i18n::text(language, name));
            });
        }
    });
}

impl GsdvGuiApp {
    /// Edit `settings` of the workspace at `workspace` and report a button. Example: M's CLI set
    /// to Claude -> its row now edits the Claude model, effort and profile; 「Save」 ->
    /// Some(Save).
    pub(super) fn nmk_settings_form(
        &mut self,
        ui: &mut Ui,
        workspace: &Path,
        settings: &mut NmkModelSettings,
    ) -> Option<Outcome> {
        let language = self.ctl.app_language;
        let tr = |source: &'static str| i18n::text(language, source);
        let index = self.ctl.workspace.slot_index_by_path(workspace)?;
        let agent_kind = self.ctl.workspace.slots[index].data.agent_kind;
        let mut outcome = None;
        egui_antd::AntScrollArea::vertical()
            .id_salt("nmk-settings")
            .max_height((ui.available_height() - FOOTER).max(120.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // First, so it is in view right after saving.
                self.due_rows(ui, workspace, &mut outcome);
                typography(ui, TextKind::Strong, tr("This workspace"));
                heading(ui, language);
                for role in AgentRole::ALL {
                    self.role_row(ui, role, settings, agent_kind);
                }
                ui.horizontal(|ui| {
                    cell(
                        ui,
                        COLUMNS[0] + COLUMNS[1] + ui.spacing().item_spacing.x,
                        |ui| {
                            typography(ui, TextKind::Secondary, tr("Shared Codex provider"));
                        },
                    );
                    ui.add(
                        egui_antd::Input::new(&mut settings.models.model_provider)
                            .placeholder(tr("empty inherits"))
                            .width(COLUMNS[2] - 8.0),
                    );
                });
                ui.add_space(12.0);
                typography(ui, TextKind::Strong, tr("Global defaults"));
                ui.horizontal(|ui| {
                    cell(ui, COLUMNS[0], |ui| {
                        typography(ui, TextKind::Secondary, "CLI");
                    });
                    cell(ui, COLUMNS[1], |ui| {
                        let value = &mut settings.defaults.agent;
                        cli_cell(ui, ("nmk-global-cli", 0), value, agent_kind, language);
                    });
                    ui.add(
                        egui_antd::Input::new(&mut settings.defaults.provider)
                            .placeholder(tr("Codex provider"))
                            .width(COLUMNS[2] - 8.0),
                    );
                });
                let built_in = gsdv_core::nmk_model::NmkDefaults::default();
                for role in AgentRole::ALL {
                    for kind in AgentKind::all() {
                        ui.horizontal(|ui| {
                            cell(
                                ui,
                                COLUMNS[0] + COLUMNS[1] + ui.spacing().item_spacing.x,
                                |ui| {
                                    let name =
                                        format!("{} · {}", role_name(role, language), kind.title());
                                    typography(ui, TextKind::Secondary, name);
                                },
                            );
                            let at = role.index() * 2 + usize::from(kind == AgentKind::Claude);
                            let inherited =
                                (built_in.model(role, kind), built_in.effort(role, kind));
                            let value = settings.defaults.roles[role.index()].get_mut(kind);
                            model_cells(
                                ui,
                                ("nmk-global-effort", at),
                                value,
                                kind,
                                inherited,
                                language,
                            );
                        });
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

    /// One role of this workspace: the cells edit the CLI the role runs with the draft as it
    /// is. Example: M inheriting Codex -> model placeholder "gpt-6.2-astra", a provider input.
    fn role_row(
        &self,
        ui: &mut Ui,
        role: AgentRole,
        settings: &mut NmkModelSettings,
        agent_kind: AgentKind,
    ) {
        let language = self.ctl.app_language;
        let at = role.index();
        let defaults = &settings.defaults;
        let inherited = defaults.agent.unwrap_or(agent_kind);
        let draft = settings.models.role_mut(role);
        ui.horizontal(|ui| {
            cell(ui, COLUMNS[0], |ui| {
                typography(ui, TextKind::Body, role_name(role, language));
            });
            cell(ui, COLUMNS[1], |ui| {
                cli_cell(
                    ui,
                    ("nmk-role-cli", at),
                    &mut draft.agent,
                    inherited,
                    language,
                );
            });
            let kind = draft.agent.unwrap_or(inherited);
            let below = (defaults.model(role, kind), defaults.effort(role, kind));
            let value = draft.models.get_mut(kind);
            model_cells(ui, ("nmk-role-effort", at), value, kind, below, language);
            cell(ui, COLUMNS[4], |ui| match kind {
                AgentKind::Codex => {
                    ui.add(
                        egui_antd::Input::new(&mut draft.provider)
                            .placeholder(i18n::text(language, "empty inherits"))
                            .width(COLUMNS[4] - 8.0),
                    );
                }
                AgentKind::Claude => {
                    let first = i18n::text(language, "Inherit");
                    let names = &self.ctl.claude_provider_names;
                    let labels: Vec<&str> = std::iter::once(first)
                        .chain(names.iter().map(String::as_str))
                        .collect();
                    let current = match draft.claude_provider.as_str() {
                        "" => first,
                        name => name,
                    };
                    let label = i18n::text(language, "Claude provider");
                    let id = ("nmk-role-profile", at);
                    if let Some(choice) = dialog_choice(ui, id, label, current, &labels) {
                        draft.claude_provider = choice
                            .checked_sub(1)
                            .map(|at| names[at].clone())
                            .unwrap_or_default();
                    }
                }
            });
        });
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
