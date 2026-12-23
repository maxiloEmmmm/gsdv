//! The one write path of the NMK role settings: CLI, model, effort and provider per NS and role,
//! and the global set behind them. A launch reads them, and a save restarts every running agent
//! that a launch would now start differently, whatever its role and whether it is busy; the front
//! end asks first with [`WorkspaceRuntime::nmk_settings_question`].
use super::*;
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_model::NmkModels;
use crate::nmk_view::NmkModelSettings;

impl WorkspaceRuntime {
    /// The settings a form starts from. Example: a fresh workspace -> every field empty
    /// (inherit).
    pub fn nmk_model_settings(&self, index: usize) -> NmkModelSettings {
        NmkModelSettings {
            ns: self.slots[index].data.nmk_settings.ns.clone(),
            global: self.nmk_defaults.clone(),
        }
    }

    /// The running agents of every workspace that saving `settings` for the workspace at `index`
    /// restarts, by rail position. Example: the global M model changed -> [(0, m1), (2, m1)].
    fn nmk_restarts(
        &self,
        index: usize,
        settings: &NmkModelSettings,
    ) -> Vec<(usize, nodes::Outdated)> {
        (0..self.slots.len())
            .flat_map(|at| {
                // The global set is every workspace's; the NS sets are only this one's.
                let outdated = if at == index {
                    self.nmk_outdated(at, settings)
                } else {
                    let mut others = self.nmk_model_settings(at);
                    others.global = settings.global.clone();
                    self.nmk_outdated(at, &others)
                };
                outdated.into_iter().map(move |agent| (at, agent))
            })
            .collect()
    }

    /// What to ask the user before `settings` are saved for the workspace at `index`: who
    /// restarts and who loses its conversation; None when nobody does. Example: M's Codex
    /// provider changed while m1 runs -> Some("Save and restart m1 now? New session for m1:
    /// the conversation does not go on."); an agent of another workspace is "m1 (shop)".
    pub fn nmk_settings_question(
        &self,
        index: usize,
        settings: &NmkModelSettings,
        language: AppLanguage,
    ) -> Option<String> {
        let restarts = self.nmk_restarts(index, settings);
        if restarts.is_empty() {
            return None;
        }
        let names = |fresh: bool| {
            let picked = restarts.iter().filter(|(_, agent)| agent.fresh || !fresh);
            picked
                .map(|(at, agent)| {
                    let folder = self.slots[*at].data.path.file_name();
                    match folder.filter(|_| *at != index) {
                        Some(name) => format!("{} ({})", agent.id, name.to_string_lossy()),
                        None => agent.id.clone(),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let fresh = names(true);
        let source = match fresh.is_empty() {
            true => "Save and restart {agents} now?",
            false => {
                "Save and restart {agents} now? New session for {fresh}: the conversation does not go on."
            }
        };
        let text = i18n::text(language, source);
        Some(
            text.replace("{agents}", &names(false))
                .replace("{fresh}", &fresh),
        )
    }

    /// Save the settings of the NS of the workspace at `index` (and the global set); the store
    /// writer puts them on disk; the agents they concern restart at once. Example: M's Codex
    /// model -> "gpt-x" while m1 runs -> m1 ends and resumes its session with that model; a
    /// parked n1 takes the new settings at its next start.
    pub(super) fn nmk_save_settings(&mut self, index: usize, settings: NmkModelSettings) {
        let restarts = self.nmk_restarts(index, &settings);
        self.slots[index].data.nmk_settings.ns = settings
            .ns
            .into_iter()
            .map(|(ns, models)| (ns, models.normalized()))
            .filter(|(_, models)| *models != NmkModels::default())
            .collect();
        let defaults = settings.global.normalized();
        if defaults != self.nmk_defaults {
            self.nmk_defaults = defaults;
            self.nmk_defaults_dirty = true;
        }
        self.mark_workspace_store_dirty();
        self.push_toast("NMK settings saved", ToastLevel::Success);
        for (at, agent) in restarts {
            self.nmk_restart_when_checked(at, &agent.id);
        }
    }
}
