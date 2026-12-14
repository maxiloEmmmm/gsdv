//! Per-role and per-node settings shared by the NMK GUI, TUI, and process launcher.
use super::AgentKind;
use super::{NmkDefaults, NmkRole};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Reasoning effort an NMK agent launches with. Only Codex offers `xhigh`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    /// `medium`.
    Medium,
    /// `high`.
    High,
    /// `xhigh`, Codex only.
    XHigh,
}

impl Effort {
    /// CLI and store spelling, e.g. XHigh -> "xhigh".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
        }
    }

    /// Parse a stored or typed level, e.g. " High " -> High, "low" -> None.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        [Self::Medium, Self::High, Self::XHigh]
            .into_iter()
            .find(|level| level.as_str().eq_ignore_ascii_case(text))
    }

    /// Choices in display order for an agent, e.g. Claude -> [Medium, High].
    pub fn levels(kind: AgentKind) -> &'static [Self] {
        match kind {
            AgentKind::Codex => &[Self::Medium, Self::High, Self::XHigh],
            AgentKind::Claude => &[Self::Medium, Self::High],
        }
    }

    /// Whether the agent accepts this level, e.g. (XHigh, Claude) -> false.
    pub fn supported(self, kind: AgentKind) -> bool {
        Self::levels(kind).contains(&self)
    }

    /// Built-in level of a role, e.g. Codex N -> XHigh, Claude K -> High.
    pub fn default_for(role: NmkRole, kind: AgentKind) -> Self {
        match (role, kind) {
            (NmkRole::N | NmkRole::M, AgentKind::Codex) => Self::XHigh,
            _ => Self::High,
        }
    }
}

impl std::fmt::Display for Effort {
    /// Print the CLI spelling, e.g. High -> "high".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Read an optional level and drop unknown spellings instead of failing the store,
/// e.g. "low" -> None.
fn lenient_effort<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Effort>, D::Error> {
    let text = Option::<String>::deserialize(input)?;
    Ok(text.as_deref().and_then(Effort::parse))
}

/// Model and effort for one agent; empty inherits the next level, e.g. the global default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSetting {
    /// Model name; empty inherits.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// Reasoning level; None inherits.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_effort"
    )]
    pub effort: Option<Effort>,
}

impl ModelSetting {
    /// Trim the model and drop a level the agent cannot use, e.g. Claude XHigh -> None.
    fn normalize(&mut self, kind: AgentKind) {
        self.model = self.model.trim().to_owned();
        self.effort = self.effort.filter(|level| level.supported(kind));
    }
}

/// Model settings of one role for both agents, kept when the role switches agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleModels {
    /// Settings used when the role runs Codex.
    pub codex: ModelSetting,
    /// Settings used when the role runs Claude.
    pub claude: ModelSetting,
}

impl RoleModels {
    /// Settings of one agent, e.g. Claude -> `claude`.
    pub fn get(&self, kind: AgentKind) -> &ModelSetting {
        match kind {
            AgentKind::Codex => &self.codex,
            AgentKind::Claude => &self.claude,
        }
    }

    /// Editable settings of one agent, e.g. Codex -> `codex`.
    pub fn get_mut(&mut self, kind: AgentKind) -> &mut ModelSetting {
        match kind {
            AgentKind::Codex => &mut self.codex,
            AgentKind::Claude => &mut self.claude,
        }
    }

    /// Normalize both agents' settings, e.g. " m " -> "m".
    pub fn normalize(&mut self) {
        for kind in AgentKind::all() {
            self.get_mut(kind).normalize(kind);
        }
    }
}

/// Project settings of one role, e.g. M runs Claude with model "claude-opus-5-5".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleSetting {
    /// Agent of the role; None inherits the global default or the workspace agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    /// Model and effort per agent.
    #[serde(flatten)]
    pub models: RoleModels,
    /// Codex provider of the role; empty inherits the shared provider.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider: String,
}

/// Current store format of [`NmkWorkspaceModels`]: 2 = per-role array.
const MODELS_FORMAT: u8 = 2;

/// Role settings for one NMK workspace. Example: M uses Codex and K uses Claude.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedModels")]
pub struct NmkWorkspaceModels {
    /// Store format; older formats are migrated on load.
    format_version: u8,
    /// Settings indexed by [`NmkRole::index`]: N, M, K.
    pub roles: [RoleSetting; 3],
    /// Shared Codex provider. Empty inherits the workspace launch setting.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model_provider: String,
}

impl Default for NmkWorkspaceModels {
    /// Empty settings in the current format, e.g. every role inherits.
    fn default() -> Self {
        Self {
            format_version: MODELS_FORMAT,
            roles: Default::default(),
            model_provider: String::new(),
        }
    }
}

/// Every format of the workspace settings as it appears on disk.
#[derive(Deserialize, Default)]
#[serde(default)]
struct SavedModels {
    /// 0: built-in models materialized; 1: flat fields; 2: `roles`.
    format_version: u8,
    /// Format 2 role array.
    roles: Option<[RoleSetting; 3]>,
    /// Shared Codex provider (all formats).
    model_provider: String,
    /// Format 0/1 N agent.
    agent_n: Option<AgentKind>,
    /// Format 0/1 M agent.
    agent_m: Option<AgentKind>,
    /// Format 0/1 K agent.
    agent_k: Option<AgentKind>,
    /// Format 0/1 Codex N model.
    codex_n: String,
    /// Format 0/1 Codex M model.
    codex_m: String,
    /// Format 0/1 Codex K model.
    codex_k: String,
    /// Format 0/1 Claude N model.
    claude_n: String,
    /// Format 0/1 Claude M model.
    claude_m: String,
    /// Format 0/1 Claude K model.
    claude_k: String,
    /// Format 0/1 Codex N effort.
    codex_n_effort: Option<String>,
    /// Format 0/1 Codex M effort.
    codex_m_effort: Option<String>,
    /// Format 0/1 Codex K effort.
    codex_k_effort: Option<String>,
    /// Format 0/1 Claude N effort.
    claude_n_effort: Option<String>,
    /// Format 0/1 Claude M effort.
    claude_m_effort: Option<String>,
    /// Format 0/1 Claude K effort.
    claude_k_effort: Option<String>,
    /// Oldest shared Claude effort, applied to roles without their own.
    claude_effort: Option<String>,
    /// Format 0/1 Codex N provider.
    codex_n_provider: String,
    /// Format 0/1 Codex M provider.
    codex_m_provider: String,
    /// Format 0/1 Codex K provider.
    codex_k_provider: String,
}

/// One role's format 0/1 fields: (role, agent, [Codex, Claude] model, effort, provider).
type LegacyRole = (
    NmkRole,
    Option<AgentKind>,
    [String; 2],
    [Option<String>; 2],
    String,
);

impl From<SavedModels> for NmkWorkspaceModels {
    /// Migrate older formats, e.g. `codex_m_effort: "medium"` -> roles[M].codex.effort.
    fn from(saved: SavedModels) -> Self {
        if saved.format_version >= MODELS_FORMAT {
            return Self {
                format_version: MODELS_FORMAT,
                roles: saved.roles.unwrap_or_default(),
                model_provider: saved.model_provider,
            };
        }
        let shared_claude = saved.claude_effort.as_deref().and_then(Effort::parse);
        let rows: [LegacyRole; 3] = [
            (
                NmkRole::N,
                saved.agent_n,
                [saved.codex_n, saved.claude_n],
                [saved.codex_n_effort, saved.claude_n_effort],
                saved.codex_n_provider,
            ),
            (
                NmkRole::M,
                saved.agent_m,
                [saved.codex_m, saved.claude_m],
                [saved.codex_m_effort, saved.claude_m_effort],
                saved.codex_m_provider,
            ),
            (
                NmkRole::K,
                saved.agent_k,
                [saved.codex_k, saved.claude_k],
                [saved.codex_k_effort, saved.claude_k_effort],
                saved.codex_k_provider,
            ),
        ];
        let mut models = Self {
            model_provider: saved.model_provider,
            ..Self::default()
        };
        for (role, agent, names, efforts, provider) in rows {
            let setting = models.role_mut(role);
            setting.agent = agent;
            setting.provider = provider;
            for ((kind, model), effort) in AgentKind::all().into_iter().zip(names).zip(efforts) {
                let mut effort = effort.as_deref().and_then(Effort::parse);
                if kind == AgentKind::Claude {
                    effort = effort.or(shared_claude);
                }
                // Format 0 stored every built-in model; those mean "inherit".
                // `opus-5.5` was the old built-in Claude name (not a CLI model id).
                let builtin = saved.format_version == 0
                    && (model == default_model(role, kind)
                        || (kind == AgentKind::Claude && model == LEGACY_CLAUDE_DEFAULT));
                *setting.models.get_mut(kind) = ModelSetting {
                    model: if builtin { String::new() } else { model },
                    effort,
                };
            }
        }
        models.normalized()
    }
}

/// Built-in Claude model name stored by format-0 settings; the Claude CLI
/// rejects it ("Model opus-5.5 isn't recognized"), so it only marks "inherit".
const LEGACY_CLAUDE_DEFAULT: &str = "opus-5.5";

/// Model used without an override, e.g. Codex K selects gpt-6.2-sol,
/// Claude selects "claude-opus-5-5" (a full model id the Claude CLI accepts).
pub fn default_model(role: NmkRole, kind: AgentKind) -> &'static str {
    match (kind, role) {
        (AgentKind::Claude, _) => "claude-opus-5-5",
        (AgentKind::Codex, NmkRole::K) => "gpt-6.2-sol",
        (AgentKind::Codex, _) => "gpt-6.2-astra",
    }
}

impl NmkWorkspaceModels {
    /// Settings of a role, e.g. K -> roles[2].
    pub fn role(&self, role: NmkRole) -> &RoleSetting {
        &self.roles[role.index()]
    }

    /// Editable settings of a role, e.g. the TUI table's M row.
    pub fn role_mut(&mut self, role: NmkRole) -> &mut RoleSetting {
        &mut self.roles[role.index()]
    }

    /// Settings role of an agent ID; unknown IDs use K, e.g. "x" -> K.
    fn role_of(id: &str) -> NmkRole {
        NmkRole::of(id).unwrap_or(NmkRole::K)
    }

    /// Resolve a Codex role override, shared default, or inherited provider. Example: k1 -> example-provider.
    pub fn codex_provider<'a>(&'a self, id: &str, inherited: Option<&'a str>) -> Option<&'a str> {
        let role = NmkRole::of(id).map_or("", |role| self.role(role).provider.as_str());
        [role, self.model_provider.as_str()]
            .into_iter()
            .map(str::trim)
            .find(|name| !name.is_empty())
            .or(inherited)
    }

    /// Resolve the role's default Agent. Example: m2 with configured M=Claude -> Claude.
    pub fn agent(&self, id: &str) -> Option<AgentKind> {
        self.role(Self::role_of(id)).agent
    }

    /// Resolve a role's base model. Example: Claude K -> claude-opus-5-5.
    pub fn model<'a>(&'a self, id: &str, kind: AgentKind, defaults: &'a NmkDefaults) -> &'a str {
        let role = Self::role_of(id);
        let value = self.role(role).models.get(kind).model.trim();
        if value.is_empty() {
            defaults.model(role, kind)
        } else {
            value
        }
    }

    /// Resolve the role's launch effort. Example: an unset Codex M uses xhigh.
    pub fn effort(&self, id: &str, kind: AgentKind, defaults: &NmkDefaults) -> Effort {
        let role = Self::role_of(id);
        self.role(role)
            .models
            .get(kind)
            .effort
            .filter(|level| level.supported(kind))
            .unwrap_or_else(|| defaults.effort(role, kind))
    }

    /// Normalize form input. Example: clearing the Codex K field restores gpt-6.2-sol.
    pub fn normalized(mut self) -> Self {
        for setting in &mut self.roles {
            setting.models.normalize();
            setting.provider = setting.provider.trim().to_owned();
        }
        self.model_provider = self.model_provider.trim().to_owned();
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
