//! Global NMK defaults inherited by a role when its project settings are empty.
use super::nmk_agent_config::{Effort, ModelSetting, RoleModels, default_model};
use super::{AgentKind, NmkRole};
use serde::{Deserialize, Serialize};

/// One store-wide default configuration, e.g. all projects may inherit the same Codex provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedDefaults")]
pub struct NmkDefaults {
    /// Global concurrent Suite runs. Empty inherits GSDV_NMK_RUN_DIRS or 3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite_concurrency: Option<std::num::NonZeroUsize>,
    /// Empty inherits the workspace agent.
    pub agent: Option<AgentKind>,
    /// Empty uses the workspace or CLI Codex provider.
    pub provider: String,
    /// Model and effort per role, indexed by [`NmkRole::index`]: N, M, K.
    pub roles: [RoleModels; 3],
}

/// Model and effort of an older global group, e.g. `codex_nm`.
#[derive(Deserialize, Default)]
#[serde(default)]
struct LegacyGroup {
    /// Model name; empty inherits the built-in.
    model: String,
    /// Level as text; empty or unknown inherits the built-in.
    effort: String,
}

impl LegacyGroup {
    /// Convert to one agent's settings, e.g. effort "xhigh" -> Some(XHigh).
    fn setting(&self) -> ModelSetting {
        ModelSetting {
            model: self.model.clone(),
            effort: Effort::parse(&self.effort),
        }
    }
}

/// Global defaults in every stored format.
#[derive(Deserialize, Default)]
#[serde(default)]
struct SavedDefaults {
    /// Global Suite concurrency.
    suite_concurrency: Option<std::num::NonZeroUsize>,
    /// Global agent.
    agent: Option<AgentKind>,
    /// Global Codex provider.
    provider: String,
    /// Current per-role settings.
    roles: Option<[RoleModels; 3]>,
    /// Older group shared by Codex N and M.
    codex_nm: Option<LegacyGroup>,
    /// Older Codex K group.
    codex_k: Option<LegacyGroup>,
    /// Older group shared by every Claude role.
    claude: Option<LegacyGroup>,
}

impl From<SavedDefaults> for NmkDefaults {
    /// Split older groups per role, e.g. `codex_nm` fills both N and M.
    fn from(saved: SavedDefaults) -> Self {
        let roles = saved.roles.unwrap_or_else(|| {
            NmkRole::ALL.map(|role| {
                let codex = match role {
                    NmkRole::K => &saved.codex_k,
                    _ => &saved.codex_nm,
                };
                RoleModels {
                    codex: codex.as_ref().map(LegacyGroup::setting).unwrap_or_default(),
                    claude: saved
                        .claude
                        .as_ref()
                        .map(LegacyGroup::setting)
                        .unwrap_or_default(),
                }
            })
        });
        Self {
            suite_concurrency: saved.suite_concurrency,
            agent: saved.agent,
            provider: saved.provider,
            roles,
        }
        .normalized()
    }
}

impl NmkDefaults {
    /// Resolve the global provider against this workspace, e.g. Claude keeps its workspace profile.
    pub fn inherited_provider<'a>(
        &'a self,
        kind: AgentKind,
        workspace: Option<&'a str>,
    ) -> Option<&'a str> {
        if kind == AgentKind::Codex && !self.provider.trim().is_empty() {
            Some(self.provider.trim())
        } else {
            workspace
        }
    }

    /// Global settings of one role and agent, e.g. (K, Claude).
    pub fn setting(&self, role: NmkRole, kind: AgentKind) -> &ModelSetting {
        self.roles[role.index()].get(kind)
    }

    /// Resolve a blank global model back to the built-in, e.g. Codex K → gpt-6.2-sol.
    pub fn model(&self, role: NmkRole, kind: AgentKind) -> &str {
        let value = self.setting(role, kind).model.trim();
        if value.is_empty() {
            default_model(role, kind)
        } else {
            value
        }
    }

    /// Resolve a blank or unsupported global effort, e.g. Claude → high.
    pub fn effort(&self, role: NmkRole, kind: AgentKind) -> Effort {
        self.setting(role, kind)
            .effort
            .filter(|level| level.supported(kind))
            .unwrap_or_else(|| Effort::default_for(role, kind))
    }

    /// Normalize editable values before saving, e.g. whitespace restores inheritance.
    pub fn normalized(mut self) -> Self {
        self.provider = self.provider.trim().to_owned();
        for role in &mut self.roles {
            role.normalize();
        }
        self
    }
}
