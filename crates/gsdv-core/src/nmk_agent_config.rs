//! Per-node overrides shared by the NMK GUI, TUI, and process launcher.
use super::AgentKind;
use super::{NmkDefaults, NmkRole};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Role defaults for one NMK workspace. Example: M uses Codex and K uses Claude.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkWorkspaceModels {
    /// Version 1 stores only model overrides. Older stores materialized every built-in model.
    #[serde(default)]
    format_version: u8,
    /// Agent used by N without an override. Empty inherits the workspace.
    pub agent_n: Option<AgentKind>,
    /// Agent used by M without an override. Empty inherits the workspace.
    pub agent_m: Option<AgentKind>,
    /// Agent used by K without an override. Empty inherits the workspace.
    pub agent_k: Option<AgentKind>,
    /// Default model for requirement agents using Codex.
    pub codex_n: String,
    /// Default model for scheduler agents using Codex.
    pub codex_m: String,
    /// Default model for worker agents using Codex.
    pub codex_k: String,
    /// Default model for requirement agents using Claude.
    pub claude_n: String,
    /// Default model for scheduler agents using Claude.
    pub claude_m: String,
    /// Default model for worker agents using Claude.
    pub claude_k: String,
    /// Codex N effort override. Empty uses xhigh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_n_effort: Option<String>,
    /// Codex M effort override. Empty uses xhigh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_m_effort: Option<String>,
    /// Codex K effort override. Empty uses high.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_k_effort: Option<String>,
    /// Claude N effort override. Empty uses high.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_n_effort: Option<String>,
    /// Claude M effort override. Empty uses high.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_m_effort: Option<String>,
    /// Claude K effort override. Empty uses high.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_k_effort: Option<String>,
    /// Shared Codex provider. Empty inherits the workspace launch setting.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model_provider: String,
    /// Codex provider for N. Empty inherits the shared provider.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub codex_n_provider: String,
    /// Codex provider for M. Empty inherits the shared provider.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub codex_m_provider: String,
    /// Codex provider for K. Empty inherits the shared provider.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub codex_k_provider: String,
}

/// Load saved defaults, e.g. a legacy shared Claude effort initializes each missing role.
pub(super) fn read_models<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<NmkWorkspaceModels, D::Error> {
    /// Legacy and current settings as they appear together on disk.
    #[derive(Deserialize)]
    struct Saved {
        /// Shared Claude effort in older stores.
        claude_effort: Option<String>,
        /// Current role-specific settings.
        #[serde(flatten)]
        models: NmkWorkspaceModels,
    }
    let Saved {
        mut models,
        claude_effort,
    } = Saved::deserialize(input)?;
    if let Some(level) =
        claude_effort.filter(|level| nmk_effort_levels(AgentKind::Claude).contains(&level.trim()))
    {
        for field in [
            &mut models.claude_n_effort,
            &mut models.claude_m_effort,
            &mut models.claude_k_effort,
        ] {
            field.get_or_insert_with(|| level.trim().to_owned());
        }
    }
    if models.format_version == 0 {
        for role in [NmkRole::N, NmkRole::M, NmkRole::K] {
            for kind in AgentKind::all() {
                let model = models.role_fields(role, kind).model;
                if model == default_model(role, kind) {
                    model.clear();
                }
            }
        }
        models.format_version = 1;
    }
    Ok(models)
}

impl Default for NmkWorkspaceModels {
    /// Initialize the role defaults, e.g. a new Codex K uses gpt-6.2-sol.
    fn default() -> Self {
        Self {
            format_version: 1,
            agent_n: None,
            agent_m: None,
            agent_k: None,
            codex_n: String::new(),
            codex_m: String::new(),
            codex_k: String::new(),
            claude_n: String::new(),
            claude_m: String::new(),
            claude_k: String::new(),
            codex_n_effort: None,
            codex_m_effort: None,
            codex_k_effort: None,
            claude_n_effort: None,
            claude_m_effort: None,
            claude_k_effort: None,
            model_provider: String::new(),
            codex_n_provider: String::new(),
            codex_m_provider: String::new(),
            codex_k_provider: String::new(),
        }
    }
}

/// One editable row of the NMK settings dialog, e.g. M using its Codex fields.
pub struct RoleFields<'a> {
    /// Model for this role and agent.
    pub model: &'a mut String,
    /// Optional reasoning effort for this agent.
    pub effort: &'a mut Option<String>,
    /// Codex role override; Claude rows display a dash.
    pub provider: Option<&'a mut String>,
}

/// Model used without an override, e.g. Codex K selects gpt-6.2-sol.
pub fn default_model(role: NmkRole, kind: AgentKind) -> &'static str {
    match (kind, role) {
        (AgentKind::Claude, _) => "opus-5.5",
        (AgentKind::Codex, NmkRole::K) => "gpt-6.2-sol",
        (AgentKind::Codex, _) => "gpt-6.2-astra",
    }
}

/// NMK effort choices in display order, e.g. only Codex offers xhigh.
pub fn nmk_effort_levels(kind: AgentKind) -> &'static [&'static str] {
    match kind {
        AgentKind::Codex => &["medium", "high", "xhigh"],
        AgentKind::Claude => &["medium", "high"],
    }
}

/// Built-in reasoning level for a role, e.g. Codex N defaults to xhigh.
pub fn default_effort(role: NmkRole, kind: AgentKind) -> &'static str {
    match (role, kind) {
        (NmkRole::N | NmkRole::M, AgentKind::Codex) => "xhigh",
        _ => "high",
    }
}

impl NmkWorkspaceModels {
    /// Editable agent selection for a settings row, e.g. M can inherit the workspace agent.
    pub fn role_agent_mut(&mut self, role: NmkRole) -> &mut Option<AgentKind> {
        match role {
            NmkRole::N => &mut self.agent_n,
            NmkRole::M => &mut self.agent_m,
            NmkRole::K => &mut self.agent_k,
        }
    }

    /// Fields for the effective agent in one settings row, e.g. Claude K has no provider field.
    pub fn role_fields(&mut self, role: NmkRole, kind: AgentKind) -> RoleFields<'_> {
        let (model, effort, provider) = match (role, kind) {
            (NmkRole::N, AgentKind::Codex) => (
                &mut self.codex_n,
                &mut self.codex_n_effort,
                Some(&mut self.codex_n_provider),
            ),
            (NmkRole::M, AgentKind::Codex) => (
                &mut self.codex_m,
                &mut self.codex_m_effort,
                Some(&mut self.codex_m_provider),
            ),
            (NmkRole::K, AgentKind::Codex) => (
                &mut self.codex_k,
                &mut self.codex_k_effort,
                Some(&mut self.codex_k_provider),
            ),
            (NmkRole::N, AgentKind::Claude) => {
                (&mut self.claude_n, &mut self.claude_n_effort, None)
            }
            (NmkRole::M, AgentKind::Claude) => {
                (&mut self.claude_m, &mut self.claude_m_effort, None)
            }
            (NmkRole::K, AgentKind::Claude) => {
                (&mut self.claude_k, &mut self.claude_k_effort, None)
            }
        };
        RoleFields {
            model,
            effort,
            provider,
        }
    }

    /// Resolve a Codex role override, shared default, or inherited provider. Example: k1 -> example-provider.
    pub fn codex_provider<'a>(&'a self, id: &str, inherited: Option<&'a str>) -> Option<&'a str> {
        let role = match NmkRole::of(id) {
            Some(NmkRole::N) => &self.codex_n_provider,
            Some(NmkRole::M) => &self.codex_m_provider,
            Some(NmkRole::K) => &self.codex_k_provider,
            None => &self.model_provider,
        };
        [role.as_str(), self.model_provider.as_str()]
            .into_iter()
            .map(str::trim)
            .find(|name| !name.is_empty())
            .or(inherited)
    }

    /// Resolve the role's default Agent. Example: m2 with configured M=Claude -> Claude.
    pub fn agent(&self, id: &str) -> Option<AgentKind> {
        match NmkRole::of(id) {
            Some(NmkRole::N) => self.agent_n,
            Some(NmkRole::M) => self.agent_m,
            _ => self.agent_k,
        }
    }

    /// Resolve a role's base model. Example: Claude K -> opus-5.5.
    pub fn model<'a>(&'a self, id: &str, kind: AgentKind, defaults: &'a NmkDefaults) -> &'a str {
        let models = match kind {
            AgentKind::Codex => [&self.codex_n, &self.codex_m, &self.codex_k],
            AgentKind::Claude => [&self.claude_n, &self.claude_m, &self.claude_k],
        };
        let role = NmkRole::of(id).unwrap_or(NmkRole::K);
        let value = match role {
            NmkRole::N => models[0],
            NmkRole::M => models[1],
            NmkRole::K => models[2],
        }
        .trim();
        if value.is_empty() {
            defaults.model(role, kind)
        } else {
            value
        }
    }

    /// Resolve the role's launch effort. Example: an unset Codex M uses xhigh.
    pub fn effort<'a>(&'a self, id: &str, kind: AgentKind, defaults: &'a NmkDefaults) -> &'a str {
        let role = NmkRole::of(id).unwrap_or(NmkRole::K);
        let value = match (kind, role) {
            (AgentKind::Claude, NmkRole::N) => &self.claude_n_effort,
            (AgentKind::Claude, NmkRole::M) => &self.claude_m_effort,
            (AgentKind::Claude, NmkRole::K) => &self.claude_k_effort,
            (AgentKind::Codex, NmkRole::N) => &self.codex_n_effort,
            (AgentKind::Codex, NmkRole::M) => &self.codex_m_effort,
            (AgentKind::Codex, NmkRole::K) => &self.codex_k_effort,
        };
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| nmk_effort_levels(kind).contains(value))
            .unwrap_or_else(|| defaults.effort(role, kind))
    }

    /// Normalize form input. Example: clearing the Codex K field restores gpt-6.2-sol.
    pub fn normalized(mut self) -> Self {
        for value in [
            &mut self.codex_n,
            &mut self.codex_m,
            &mut self.codex_k,
            &mut self.claude_n,
            &mut self.claude_m,
            &mut self.claude_k,
        ] {
            *value = value.trim().to_owned();
        }
        for (kind, value) in [
            (AgentKind::Codex, &mut self.codex_n_effort),
            (AgentKind::Codex, &mut self.codex_m_effort),
            (AgentKind::Codex, &mut self.codex_k_effort),
            (AgentKind::Claude, &mut self.claude_n_effort),
            (AgentKind::Claude, &mut self.claude_m_effort),
            (AgentKind::Claude, &mut self.claude_k_effort),
        ] {
            *value = value
                .as_deref()
                .map(str::trim)
                .filter(|level| nmk_effort_levels(kind).contains(level))
                .map(str::to_owned);
        }
        for provider in [
            &mut self.model_provider,
            &mut self.codex_n_provider,
            &mut self.codex_m_provider,
            &mut self.codex_k_provider,
        ] {
            *provider = provider.trim().to_owned();
        }
        self
    }
}

/// The settings of one logical agent. Older workspaces inherit provider defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkAgentConfig {
    /// Legacy model override retained until this node is edited or switched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Per-CLI model selections, e.g. a worker keeps its Codex model after using Claude.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub models: std::collections::BTreeMap<AgentKind, String>,
    /// Explicit Claude settings profile, independent of the Codex backend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_provider: Option<String>,
    /// Codex provider for this node. None inherits the prior workspace or launch default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_provider: Option<String>,
    /// Base directory for opening relative files referenced in this terminal.
    pub helix_work_dir: Option<PathBuf>,
    /// A user-stopped node stays stopped until explicitly started.
    pub stopped: bool,
}

impl NmkAgentConfig {
    /// Read a node override, e.g. an untouched Codex model stays empty in its editor.
    pub fn model_override(&self, kind: AgentKind) -> Option<&str> {
        self.models
            .get(&kind)
            .or(self.model.as_ref())
            .map(String::as_str)
    }

    /// Bind older untyped data before changing CLI, e.g. an old Codex model stays with Codex.
    pub fn bind_model(&mut self, kind: AgentKind) {
        if let Some(model) = self.model.take() {
            self.models.entry(kind).or_insert(model);
        }
    }

    /// Return only the chosen CLI's explicit provider, e.g. a Claude node never shows its Codex override.
    pub fn provider_override(&self, kind: AgentKind) -> Option<&str> {
        match kind {
            AgentKind::Codex => self.model_provider.as_deref(),
            AgentKind::Claude => self.claude_provider.as_deref(),
        }
    }
}

/// One command from an agent's menu. Example: Restart with resume=false begins a new session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NmkAgentAction {
    /// Start the node with its saved session.
    Start,
    /// Stop its process and retain its settings.
    Stop,
    /// Restart the node, optionally resuming the selected provider's session.
    Restart { resume: bool },
    /// Change the provider selected for this node.
    Switch(AgentKind),
    /// Set or clear the model name.
    Model(Option<String>),
    /// Set or clear this node's Codex provider.
    ModelProvider(Option<String>),
    /// Set or clear the code navigation cwd.
    HelixWorkDir(Option<PathBuf>),
    /// Change the display label of a manager or worker.
    Rename(String),
}
