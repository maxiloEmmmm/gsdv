//! Global NMK defaults inherited by a role when its project settings are empty.
use super::nmk_agent_config::{Effort, ModelSetting, RoleModels, default_model};
use super::AgentKind;
use crate::nmk_ledger::AgentRole;
use serde::{Deserialize, Serialize};

/// One store-wide default configuration, e.g. all projects may inherit the same Codex provider.
/// Missing fields load as empty (inherit), unknown ones (e.g. the older `codex_nm`, `codex_k`
/// and `claude` groups) are ignored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkDefaults {
    /// Empty inherits the workspace agent.
    pub agent: Option<AgentKind>,
    /// Empty uses the workspace or CLI Codex provider.
    pub provider: String,
    /// Model and effort per role, indexed by [`AgentRole::index`]: Main, N, M. Stored as
    /// `role_models`; the N/M/K `roles` of older stores are ignored.
    #[serde(rename = "role_models")]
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

    /// Global settings of one role and agent, e.g. (M, Claude).
    pub fn setting(&self, role: AgentRole, kind: AgentKind) -> &ModelSetting {
        self.roles[role.index()].get(kind)
    }

    /// Resolve a blank global model back to the built-in, e.g. Codex M → gpt-6.2-astra.
    pub fn model(&self, role: AgentRole, kind: AgentKind) -> &str {
        let value = self.setting(role, kind).model.trim();
        if value.is_empty() {
            default_model(kind)
        } else {
            value
        }
    }

    /// Resolve a blank or unsupported global effort, e.g. Claude → high.
    pub fn effort(&self, role: AgentRole, kind: AgentKind) -> Effort {
        self.setting(role, kind)
            .effort
            .filter(|level| level.supported(kind))
            .unwrap_or_else(|| Effort::default_for(kind))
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
