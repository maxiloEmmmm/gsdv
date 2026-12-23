//! How the store spells the NMK settings, older spellings included, so an update keeps what the
//! user had set. Written is only the present form.
use super::nmk_agent_config::{NmkModels, RoleModels, RoleSetting};
use super::{AgentKind, NmkPlace, NmkSettings, WorkspaceMode};
use crate::nmk_ledger::MAIN_NS;
use serde::Deserialize;
use std::collections::BTreeMap;

/// One set of settings as stored: `talk` and `m`, or the older global defaults with one CLI and
/// Codex provider for every role and `role_models` for Main, N, M.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct StoredModels {
    /// The main dialogue and N.
    talk: RoleSetting,
    /// M.
    m: RoleSetting,
    /// Older: the CLI of every role.
    agent: Option<AgentKind>,
    /// Older: the Codex provider of every role.
    provider: String,
    /// Older: model and effort of Main, N, M.
    role_models: Vec<RoleModels>,
}

impl From<StoredModels> for NmkModels {
    /// Example: older {provider: "frank", role_models: [..]} -> talk and m both on frank.
    fn from(stored: StoredModels) -> Self {
        let mut models = Self {
            talk: stored.talk,
            m: stored.m,
        };
        for (role, older) in [(&mut models.talk, 0), (&mut models.m, 2)] {
            role.agent = role.agent.or(stored.agent);
            if role.provider.is_empty() {
                role.provider.clone_from(&stored.provider);
            }
            if let Some(older) = stored.role_models.get(older)
                && role.models == RoleModels::default()
            {
                role.models = older.clone();
            }
        }
        models
    }
}

/// The older settings of a whole workspace.
#[derive(Default, Deserialize)]
#[serde(default)]
struct WorkspaceModels {
    /// Main, N, M.
    roles: Vec<RoleSetting>,
    /// The Codex provider they shared.
    model_provider: String,
}

/// A workspace's NMK settings as stored: `ns`, or the older `models` of the whole workspace.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct StoredSettings {
    /// The view the workspace shows.
    mode: WorkspaceMode,
    /// Where the user was in the NMK view.
    place: NmkPlace,
    /// Settings by NS ID.
    ns: BTreeMap<String, NmkModels>,
    /// Older: one set for the workspace.
    models: WorkspaceModels,
}

impl From<StoredSettings> for NmkSettings {
    /// Example: older {models: {roles: [Main on gpt-x, {}, {}]}} -> NS Main {talk: gpt-x}.
    fn from(stored: StoredSettings) -> Self {
        let mut ns = stored.ns;
        let mut older = stored.models.roles.into_iter();
        let (main, n, m) = (older.next(), older.next(), older.next());
        let main = main.filter(|main| *main != RoleSetting::default());
        let mut models = NmkModels {
            talk: main.or(n).unwrap_or_default(),
            m: m.unwrap_or_default(),
        };
        for role in [&mut models.talk, &mut models.m] {
            if role.provider.is_empty() {
                role.provider.clone_from(&stored.models.model_provider);
            }
        }
        if ns.is_empty() && models != NmkModels::default() {
            ns.insert(MAIN_NS.to_owned(), models);
        }
        Self {
            mode: stored.mode,
            place: stored.place,
            ns,
        }
    }
}
