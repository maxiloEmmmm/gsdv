//! Per-node overrides shared by the NMK GUI, TUI, and process launcher.
use super::AgentKind;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Role defaults for one NMK workspace. Example: M uses Codex and K uses Claude.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NmkWorkspaceModels {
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
    /// Compatibility fallback from stores saved before per-node Provider selection.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model_provider: String,
}

impl Default for NmkWorkspaceModels {
    /// Initialize the role defaults, e.g. a new Codex K uses gpt-6.2-sol.
    fn default() -> Self {
        Self {
            agent_n: None,
            agent_m: None,
            agent_k: None,
            codex_n: "gpt-6.2-astra".into(),
            codex_m: "gpt-6.2-astra".into(),
            codex_k: "gpt-6.2-sol".into(),
            claude_n: "opus-5.5".into(),
            claude_m: "opus-5.5".into(),
            claude_k: "opus-5.5".into(),
            model_provider: String::new(),
        }
    }
}

impl NmkWorkspaceModels {
    /// Resolve the role's default Agent. Example: m2 with configured M=Claude -> Claude.
    pub fn agent(&self, id: &str) -> Option<AgentKind> {
        if id.starts_with("n-") {
            self.agent_n
        } else if id.starts_with('m') {
            self.agent_m
        } else {
            self.agent_k
        }
    }

    /// Resolve a role's base model. Example: Claude K -> opus-5.5.
    pub fn model(&self, id: &str, kind: AgentKind) -> &str {
        let models = match kind {
            AgentKind::Codex => [&self.codex_n, &self.codex_m, &self.codex_k],
            AgentKind::Claude => [&self.claude_n, &self.claude_m, &self.claude_k],
        };
        if id.starts_with("n-") {
            models[0]
        } else if id.starts_with('m') {
            models[1]
        } else {
            models[2]
        }
    }

    /// Normalize form input. Example: clearing the Codex K field restores gpt-6.2-sol.
    pub fn normalized(mut self) -> Self {
        let defaults = Self::default();
        for (value, default) in [
            (&mut self.codex_n, defaults.codex_n),
            (&mut self.codex_m, defaults.codex_m),
            (&mut self.codex_k, defaults.codex_k),
            (&mut self.claude_n, defaults.claude_n),
            (&mut self.claude_m, defaults.claude_m),
            (&mut self.claude_k, defaults.claude_k),
        ] {
            *value = if value.trim().is_empty() {
                default
            } else {
                value.trim().to_owned()
            };
        }
        self.model_provider = self.model_provider.trim().to_owned();
        self
    }
}

/// The settings of one logical agent. Older workspaces inherit provider defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NmkAgentConfig {
    /// Model override forwarded to this provider process.
    pub model: Option<String>,
    /// Codex provider for this node. None inherits the prior workspace or launch default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_provider: Option<String>,
    /// Working directory for this agent process.
    pub work_dir: Option<PathBuf>,
    /// Base directory for opening relative files referenced in this terminal.
    pub helix_work_dir: Option<PathBuf>,
    /// A user-stopped node stays stopped until explicitly started.
    pub stopped: bool,
}

/// One command from an agent's menu. Example: Restart with resume=false begins a new session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NmkAgentAction {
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
    /// Set or clear the process cwd.
    WorkDir(Option<PathBuf>),
    /// Set or clear the code navigation cwd.
    HelixWorkDir(Option<PathBuf>),
    /// Change the display label of a manager or worker.
    Rename(String),
}
