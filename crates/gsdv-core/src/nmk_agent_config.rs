//! The settings an NMK agent launches with, shared by the GUI, the TUI and the process launcher:
//! one set per NS and one global set behind them, each for the two kinds of agents. A K has none:
//! it runs inside its M.
use super::AgentKind;
use crate::nmk_ledger::AgentRole;
use serde::{Deserialize, Serialize};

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

    /// Built-in level of a CLI, the same for every role, e.g. Codex -> XHigh, Claude -> High.
    pub fn default_for(kind: AgentKind) -> Self {
        match kind {
            AgentKind::Codex => Self::XHigh,
            AgentKind::Claude => Self::High,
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

/// Whom one setting covers. The main dialogue and N are the same to the user: agents they talk
/// with; an M works by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingRole {
    /// The main dialogue and every N.
    Talk,
    /// Every M.
    M,
}

impl SettingRole {
    /// Both, in display order.
    pub const ALL: [Self; 2] = [Self::Talk, Self::M];

    /// Name in the forms before translation, e.g. Talk -> "Main dialogue / N".
    pub fn title(self) -> &'static str {
        match self {
            Self::Talk => "Main dialogue / N",
            Self::M => "M",
        }
    }
}

impl From<AgentRole> for SettingRole {
    /// The setting an agent's role reads, e.g. N -> Talk.
    fn from(role: AgentRole) -> Self {
        match role {
            AgentRole::Main | AgentRole::N => Self::Talk,
            AgentRole::M => Self::M,
        }
    }
}

/// Settings of one [`SettingRole`], e.g. M runs Claude with model "claude-opus-5-5". Everything
/// empty inherits the next level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleSetting {
    /// CLI, e.g. Some(Claude).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    /// Model and effort per CLI.
    #[serde(flatten)]
    pub models: RoleModels,
    /// Codex provider, e.g. "frank".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider: String,
    /// Claude settings profile (`~/.gsdv/claudes/<name>.json`), e.g. "work".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub claude_provider: String,
}

impl RoleSetting {
    /// The provider of one CLI, e.g. Codex -> "frank"; "" inherits.
    pub fn provider(&self, kind: AgentKind) -> &str {
        match kind {
            AgentKind::Codex => self.provider.trim(),
            AgentKind::Claude => self.claude_provider.trim(),
        }
    }

    /// Trim the texts and drop levels a CLI does not have, e.g. " m " -> "m".
    fn normalize(&mut self) {
        self.models.normalize();
        self.provider = self.provider.trim().to_owned();
        self.claude_provider = self.claude_provider.trim().to_owned();
    }
}

/// One set of settings: of an NS, or the global one behind all of them. Example: {talk: Codex on
/// frank, m: Claude}.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "super::nmk_stored::StoredModels")]
pub struct NmkModels {
    /// The main dialogue and N.
    pub talk: RoleSetting,
    /// M.
    pub m: RoleSetting,
}

/// Model used without a setting, the same for every role, e.g. Codex -> gpt-6.2-astra,
/// Claude -> "claude-opus-5-5" (a full model id the Claude CLI accepts).
pub fn default_model(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "claude-opus-5-5",
        AgentKind::Codex => "gpt-6.2-astra",
    }
}

impl NmkModels {
    /// Settings of one role, e.g. M -> `m`.
    pub fn role(&self, role: SettingRole) -> &RoleSetting {
        match role {
            SettingRole::Talk => &self.talk,
            SettingRole::M => &self.m,
        }
    }

    /// Editable settings of one role, e.g. Talk -> `talk`.
    pub fn role_mut(&mut self, role: SettingRole) -> &mut RoleSetting {
        match role {
            SettingRole::Talk => &mut self.talk,
            SettingRole::M => &mut self.m,
        }
    }

    /// The CLI of a role, its own or the global one. Example: M on Claude -> Some(Claude);
    /// neither set -> None (the workspace's CLI).
    pub fn agent(&self, role: SettingRole, global: &Self) -> Option<AgentKind> {
        self.role(role).agent.or(global.role(role).agent)
    }

    /// The model of a role on a CLI: its own, the global one, the built-in one.
    /// Example: (Talk, Claude) set nowhere -> "claude-opus-5-5".
    pub fn model<'a>(&'a self, role: SettingRole, kind: AgentKind, global: &'a Self) -> &'a str {
        [self, global]
            .into_iter()
            .map(|set| set.role(role).models.get(kind).model.trim())
            .find(|model| !model.is_empty())
            .unwrap_or_else(|| default_model(kind))
    }

    /// The effort of a role on a CLI, resolved like the model. Example: (M, Codex) set nowhere ->
    /// XHigh.
    pub fn effort(&self, role: SettingRole, kind: AgentKind, global: &Self) -> Effort {
        [self, global]
            .into_iter()
            .filter_map(|set| set.role(role).models.get(kind).effort)
            .find(|level| level.supported(kind))
            .unwrap_or_else(|| Effort::default_for(kind))
    }

    /// The provider of a role on a CLI: its own, the global one, else None (the workspace's).
    /// Example: (M, Codex) with only the global "frank" -> Some("frank").
    pub fn provider<'a>(
        &'a self,
        role: SettingRole,
        kind: AgentKind,
        global: &'a Self,
    ) -> Option<&'a str> {
        [self, global]
            .into_iter()
            .map(|set| set.role(role).provider(kind))
            .find(|name| !name.is_empty())
    }

    /// Form input ready to save. Example: a model of only spaces -> empty (inherit).
    pub fn normalized(mut self) -> Self {
        self.talk.normalize();
        self.m.normalize();
        self
    }
}
