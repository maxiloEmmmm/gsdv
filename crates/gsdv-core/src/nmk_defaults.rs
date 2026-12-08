//! Global NMK defaults inherited by a role when its project settings are empty.
use super::nmk_agent_config::{default_effort, default_model, nmk_effort_levels};
use super::{AgentKind, NmkRole};
use serde::{Deserialize, Serialize};

/// Default model and effort shared by one role group, e.g. Codex N and M.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleDefaults {
    /// Model name used when the project leaves Model at D.
    pub model: String,
    /// Reasoning level used when the project leaves Effort at D.
    pub effort: String,
}

/// One store-wide default configuration, e.g. all projects may inherit the same Codex provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkDefaults {
    /// Global concurrent Suite runs. Empty inherits GSDV_NMK_RUN_DIRS or 3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite_concurrency: Option<std::num::NonZeroUsize>,
    /// Empty inherits the workspace agent.
    pub agent: Option<AgentKind>,
    /// Empty uses the workspace or CLI Codex provider.
    pub provider: String,
    /// Codex requirement and manager roles.
    pub codex_nm: RoleDefaults,
    /// Codex worker role.
    pub codex_k: RoleDefaults,
    /// All Claude roles.
    pub claude: RoleDefaults,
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

    /// Select the role's global settings, e.g. Claude K uses the Claude group.
    pub fn group(&self, role: NmkRole, kind: AgentKind) -> &RoleDefaults {
        match (kind, role) {
            (AgentKind::Claude, _) => &self.claude,
            (AgentKind::Codex, NmkRole::K) => &self.codex_k,
            _ => &self.codex_nm,
        }
    }

    /// Resolve a blank global model back to the built-in, e.g. Codex K → gpt-6.2-sol.
    pub fn model(&self, role: NmkRole, kind: AgentKind) -> &str {
        let value = self.group(role, kind).model.trim();
        if value.is_empty() {
            default_model(role, kind)
        } else {
            value
        }
    }

    /// Resolve a blank or unsupported global effort, e.g. Claude → high.
    pub fn effort(&self, role: NmkRole, kind: AgentKind) -> &str {
        let value = self.group(role, kind).effort.trim();
        if nmk_effort_levels(kind).contains(&value) {
            value
        } else {
            default_effort(role, kind)
        }
    }

    /// Normalize editable values before saving, e.g. whitespace restores inheritance.
    pub fn normalized(mut self) -> Self {
        self.provider = self.provider.trim().to_owned();
        for (kind, group) in [
            (AgentKind::Codex, &mut self.codex_nm),
            (AgentKind::Codex, &mut self.codex_k),
            (AgentKind::Claude, &mut self.claude),
        ] {
            group.model = group.model.trim().to_owned();
            if !nmk_effort_levels(kind).contains(&group.effort.as_str()) {
                group.effort.clear();
            }
        }
        self
    }
}
