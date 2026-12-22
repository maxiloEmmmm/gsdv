//! The one write path of the NMK role settings: CLI, model, effort and provider
//! per NS and role, and the global set behind them. A launch reads them; saving never touches
//! a running agent.
use super::*;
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

    /// Save the settings of the NS of the workspace at `index` (and the global set); the store
    /// writer puts them on disk. Running agents keep theirs until they start again. Example:
    /// M's Codex model -> "gpt-x" while m1 runs -> m1 keeps running, the toast names it.
    pub(super) fn nmk_save_settings(&mut self, index: usize, settings: NmkModelSettings) {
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
        let due: Vec<String> = self.nmk_settings_due(index).into_keys().collect();
        let mut text = "NMK settings saved; they apply at each agent's next start".to_owned();
        if !due.is_empty() {
            text.push_str(&format!(
                ". Still on the old ones: {} (each one's row says what applies them)",
                due.join(", ")
            ));
        }
        self.push_toast(text, ToastLevel::Success);
    }
}
