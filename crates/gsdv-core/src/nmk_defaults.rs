//! Global NMK defaults inherited by a role when its project settings are empty.
use super::nmk_agent_config::{Effort, ModelSetting, RoleModels, default_model};
use super::{AgentKind, NmkRole};
use serde::{Deserialize, Serialize};

/// One store-wide default configuration, e.g. all projects may inherit the same Codex provider.
/// Missing fields load as empty (inherit), unknown ones (e.g. the older `codex_nm`, `codex_k`
/// and `claude` groups) are ignored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkDefaults {
    /// Global concurrent `--cmd` runs (checkouts). Empty inherits GSDV_NMK_RUN_DIRS or 3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite_concurrency: Option<std::num::NonZeroUsize>,
    /// Empty inherits the workspace agent.
    pub agent: Option<AgentKind>,
    /// Empty uses the workspace or CLI Codex provider.
    pub provider: String,
    /// Model and effort per role, indexed by [`NmkRole::index`]: N, M, K.
    pub roles: [RoleModels; 3],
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
