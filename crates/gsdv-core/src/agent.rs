use std::env;
use std::fmt;
use std::path::Path;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    #[default]
    Codex,
    Claude,
}

impl AgentKind {
    pub fn integration(self) -> &'static dyn AgentIntegration {
        match self {
            Self::Codex => &CODEX_INTEGRATION,
            Self::Claude => &CLAUDE_INTEGRATION,
        }
    }

    pub fn command(self) -> &'static str {
        self.integration().command()
    }

    pub fn title(self) -> &'static str {
        self.integration().title()
    }

    pub fn env_name(self) -> &'static str {
        self.integration().env_name()
    }

    pub fn args(self, session_id: Option<&str>) -> Vec<String> {
        self.integration().args(session_id)
    }

    /// Returns effort levels supported by this agent CLI.
    pub fn effort_levels(self) -> &'static [&'static str] {
        match self {
            Self::Codex => &["low", "medium", "high", "xhigh"],
            Self::Claude => &["low", "medium", "high", "xhigh", "max"],
        }
    }

    /// Returns whether an effort value is valid for this agent CLI.
    pub fn supports_effort(self, effort: &str) -> bool {
        self.effort_levels().contains(&effort.trim())
    }

    /// Returns whether this agent CLI supports Codex service tier fast mode.
    pub fn supports_fast_mode(self) -> bool {
        matches!(self, Self::Codex)
    }

    /// Reports support for per-slot providers. Example: Claude settings profiles -> true.
    pub fn supports_model_provider(self) -> bool {
        matches!(self, Self::Codex | Self::Claude)
    }

    pub fn all() -> [Self; 2] {
        [Self::Codex, Self::Claude]
    }
}

pub trait AgentIntegration: Sync {
    fn command(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn env_name(&self) -> &'static str;
    fn args(&self, session_id: Option<&str>) -> Vec<String>;
}

struct CodexIntegration;
struct ClaudeIntegration;

static CODEX_INTEGRATION: CodexIntegration = CodexIntegration;
static CLAUDE_INTEGRATION: ClaudeIntegration = ClaudeIntegration;

impl AgentIntegration for CodexIntegration {
    fn command(&self) -> &'static str {
        "codex"
    }

    fn title(&self) -> &'static str {
        "codex"
    }

    fn env_name(&self) -> &'static str {
        "codex"
    }

    /// Codex CLI args for one gsdv terminal. Example: Some("t1") ->
    /// `--no-daemon resume --dangerously-bypass-approvals-and-sandbox t1`.
    ///
    /// `--no-daemon` keeps the session in this process: Codex 0.174+ otherwise runs it in the
    /// user's shared background server, whose hooks get that server's environment (no
    /// `GSDV_AGENT_ID`), so gsdv never learns the session id and a later Resume starts anew.
    fn args(&self, session_id: Option<&str>) -> Vec<String> {
        let mut args = vec!["--no-daemon".to_string()];
        if let Some(session_id) = session_id.filter(|value| !value.is_empty()) {
            args.extend([
                "resume".to_string(),
                "--dangerously-bypass-approvals-and-sandbox".to_string(),
                session_id.to_string(),
            ]);
        } else {
            args.push("--dangerously-bypass-approvals-and-sandbox".to_string());
        }
        args
    }
}

impl AgentIntegration for ClaudeIntegration {
    fn command(&self) -> &'static str {
        "claude"
    }

    fn title(&self) -> &'static str {
        "claude"
    }

    fn env_name(&self) -> &'static str {
        "claude"
    }

    fn args(&self, session_id: Option<&str>) -> Vec<String> {
        let mut args = vec!["--dangerously-skip-permissions".to_string()];
        if let Some(session_id) = session_id.filter(|value| !value.is_empty()) {
            args.push("--resume".to_string());
            args.push(session_id.to_string());
        }
        args
    }
}

impl FromStr for AgentKind {
    type Err = AgentKindParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "codex" => Ok(Self::Codex),
            "claude" => Ok(Self::Claude),
            _ => Err(AgentKindParseError {
                value: value.to_string(),
            }),
        }
    }
}

impl fmt::Display for AgentKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.env_name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentKindParseError {
    value: String,
}

impl fmt::Display for AgentKindParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "unsupported agent kind {}", self.value)
    }
}

impl std::error::Error for AgentKindParseError {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentLaunchConfig {
    pub kind: AgentKind,
    pub kind_explicit: bool,
    pub coder_args: Vec<String>,
}

impl AgentLaunchConfig {
    /// Read an inherited Codex setting from the launch args. Example: -c model_provider="example-provider" -> example-provider.
    pub fn codex_launch_value(&self, setting: &str) -> Option<String> {
        let mut value = None;
        let mut args = self.coder_args.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            if arg == "--" {
                break;
            }
            let raw = match arg {
                "-m" | "--model" if setting == "model" => {
                    value = args.next().map(str::to_owned);
                    continue;
                }
                "-m" | "--model" => {
                    args.next();
                    continue;
                }
                "-c" | "--config" => args.next(),
                _ => {
                    if setting == "model"
                        && let Some(model) = arg.strip_prefix("--model=")
                    {
                        value = Some(model.to_owned());
                    }
                    arg.strip_prefix("--config=")
                        .or_else(|| arg.strip_prefix("-c="))
                }
            };
            if let Some((key, raw)) = raw.and_then(|raw| raw.split_once('='))
                && key.trim() == setting
            {
                let raw = raw.trim();
                value = serde_json::from_str::<String>(raw).ok().or_else(|| {
                    Some(
                        raw.strip_prefix('\'')
                            .and_then(|v| v.strip_suffix('\''))
                            .unwrap_or(raw)
                            .to_owned(),
                    )
                });
            }
        }
        value.filter(|value| !value.is_empty())
    }

    pub fn from_env_args() -> Self {
        Self::from_args(env::args().skip(1))
    }

    /// Startup Agent config shared by GUI and TUI: `--agent` wins; otherwise the saved default
    /// kind; with neither, probe PATH once and save the result as the default.
    ///
    /// Example: no `--agent`, nothing saved, only `claude` on PATH -> `kind: Claude` (saved).
    pub fn resolve() -> Self {
        let mut config = Self::from_env_args();
        if !config.kind_explicit {
            config.kind = crate::data::load_default_agent_kind().unwrap_or_else(|| {
                let kind = crate::workspace::model::default_agent_kind_from_available_commands();
                // An unreadable store refuses the write and is reported once at start.
                let _ = crate::data::save_default_agent_kind(kind);
                kind
            });
        }
        config
    }

    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let mut config = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if let Some(value) = arg.strip_prefix("--agent=") {
                if let Ok(kind) = value.parse() {
                    config.kind = kind;
                    config.kind_explicit = true;
                }
                continue;
            }
            if arg == "--agent" {
                if let Some(value) = args.next()
                    && let Ok(kind) = value.parse()
                {
                    config.kind = kind;
                    config.kind_explicit = true;
                }
                continue;
            }
            if let Some(value) = arg.strip_prefix("--coder-arg=") {
                config.coder_args.push(value.to_string());
                continue;
            }
            if arg == "--coder-arg"
                && let Some(value) = args.next()
            {
                config.coder_args.push(value);
            }
        }
        config
    }

    /// Builds CLI args for the configured default agent.
    pub fn args(&self, session_id: Option<&str>) -> Vec<String> {
        self.args_for(self.kind, session_id, None, None, None, None, None)
    }

    /// Builds CLI args and applies per-agent overrides when present.
    pub fn args_for(
        &self,
        kind: AgentKind,
        session_id: Option<&str>,
        model: Option<&str>,
        model_provider: Option<&str>,
        effort: Option<&str>,
        fast_mode: Option<bool>,
        resume_cwd: Option<&Path>,
    ) -> Vec<String> {
        let mut args = kind.args(session_id);
        if let Some(cwd) = normalized_codex_resume_cwd_arg(kind, session_id, resume_cwd) {
            args.splice(0..0, ["-C".to_string(), cwd.display().to_string()]);
        }
        args.extend(self.coder_args.iter().cloned());
        if let Some(model) = normalized_agent_model_arg(model) {
            args.push("--model".to_string());
            args.push(model.to_string());
        }
        if let Some(provider) = normalized_agent_model_provider_arg(kind, model_provider) {
            args.push("-c".to_string());
            args.push(format!(
                "model_provider={}",
                codex_config_basic_string(provider)
            ));
        }
        if let Some(effort) = normalized_agent_effort_arg(kind, effort) {
            match kind {
                AgentKind::Codex => {
                    args.push("-c".to_string());
                    args.push(format!("model_reasoning_effort=\"{effort}\""));
                }
                AgentKind::Claude => {
                    args.push("--effort".to_string());
                    args.push(effort.to_string());
                }
            }
        }
        if let Some(service_tier) = normalized_agent_fast_mode_arg(kind, fast_mode) {
            args.push("-c".to_string());
            args.push(format!("service_tier=\"{service_tier}\""));
        }
        args
    }
}

/// Returns a non-empty model override suitable for CLI args.
fn normalized_agent_model_arg(model: Option<&str>) -> Option<&str> {
    model.map(str::trim).filter(|value| !value.is_empty())
}

/// Returns a non-empty Codex model provider override suitable for CLI args.
fn normalized_agent_model_provider_arg(kind: AgentKind, provider: Option<&str>) -> Option<&str> {
    if kind != AgentKind::Codex {
        return None;
    }
    provider.map(str::trim).filter(|value| !value.is_empty())
}

/// Escapes a value for Codex `-c key=<basic string>` CLI overrides.
fn codex_config_basic_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character => escaped.push(character),
        }
    }
    escaped.push('"');
    escaped
}

/// One-shot Codex `-c` override that trusts one working directory for this session only,
/// without writing `~/.codex/config.toml`.
///
/// Codex looks up `projects."<cwd>"` first (canonical spelling, then the literal one) and only
/// then the main repository root of a linked worktree, so trusting the cwd is enough. The key
/// path of `-c` is split on every `.` and keeps quotes, so a path cannot be a dotted key: the
/// whole `projects` table is passed inline. See tests/e2e/third_party/codex_trust.sh.
/// Example: /tmp/w/k1 -> `projects={"/private/tmp/w/k1"={trust_level="trusted"},"/tmp/w/k1"={trust_level="trusted"}}`.
pub fn codex_trust_override(cwd: &Path) -> String {
    let literal = cwd.display().to_string();
    let canonical = std::fs::canonicalize(cwd)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| literal.clone());
    let mut keys = vec![canonical];
    if keys[0] != literal {
        keys.push(literal);
    }
    let entries = keys
        .iter()
        .map(|key| {
            format!(
                "{}={{trust_level=\"trusted\"}}",
                codex_config_basic_string(key)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("projects={{{entries}}}")
}

/// Returns Codex's explicit cwd arg for resume sessions.
fn normalized_codex_resume_cwd_arg<'a>(
    kind: AgentKind,
    session_id: Option<&str>,
    cwd: Option<&'a Path>,
) -> Option<&'a Path> {
    if kind != AgentKind::Codex || session_id.is_none_or(|value| value.trim().is_empty()) {
        return None;
    }
    cwd.filter(|path| path.is_dir())
}

/// Returns a valid effort override suitable for the selected agent CLI.
fn normalized_agent_effort_arg(kind: AgentKind, effort: Option<&str>) -> Option<&str> {
    effort
        .map(str::trim)
        .filter(|value| kind.supports_effort(value))
}

/// Returns Codex's CLI service tier override for one fast mode state.
fn normalized_agent_fast_mode_arg(
    kind: AgentKind,
    fast_mode: Option<bool>,
) -> Option<&'static str> {
    if !kind.supports_fast_mode() {
        return None;
    }
    match fast_mode {
        Some(true) => Some("fast"),
        Some(false) => Some("default"),
        None => None,
    }
}

#[cfg(test)]
#[path = "agent_test.rs"]
mod agent_test;
