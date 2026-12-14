//! Launch arguments, paths and hook environment for workspace terminal sessions.
use crate::agent::{AgentKind, AgentLaunchConfig};
use crate::data::{self, NetworkSettings, SubagentViewData, WorkspaceActivity, WorkspaceViewData};
use crate::hook;
use anyhow::Result;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TerminalSurfaceKind {
    Agent,
    Workspace,
    Helix,
}

/// Terminal spawn/sync 所需的 workspace 轻量元数据。
///
/// Example: workspace with large outline -> terminal receives only launch fields.
#[derive(Debug, Clone)]
pub struct TerminalWorkspaceMetadata {
    /// Workspace display name used by terminal chrome.
    pub name: String,
    /// Workspace root used for cwd, env, and history lookup.
    pub path: PathBuf,
    /// Agent implementation used when spawning an Agent terminal.
    pub agent_kind: AgentKind,
    /// Optional per-agent model override.
    pub agent_model: Option<String>,
    /// Optional per-agent model provider override.
    pub agent_model_provider: Option<String>,
    /// Optional per-agent effort override.
    pub agent_effort: Option<String>,
    /// Optional per-agent fast-mode override.
    pub agent_fast_mode: Option<bool>,
    /// Optional per-agent working directory override.
    pub agent_work_dir: Option<PathBuf>,
    /// Optional per-agent Helix lookup directory.
    pub helix_work_dir: Option<PathBuf>,
    /// Stable hook id exported to Agent child processes.
    pub agent_id: String,
    /// Last known resumable Agent session id.
    pub session_id: Option<String>,
    /// Codex threads of other providers a new session may continue after its provider
    /// changed, e.g. [the old frank thread] when the node moved to openai: the launch tells the
    /// new session where the newest one's rollout is, so it reads it and carries on (no
    /// re-delivery). Empty for a resumed session.
    pub continue_sessions: Vec<String>,
    /// A K only: the change of its current assignment. The note is given only when the old
    /// thread's last assignment was this same change (O-49), e.g. Some("c23"); None for N, M
    /// and plain agents, which always get it.
    pub continue_change: Option<String>,
    /// Last known Agent activity shown by terminal chrome.
    pub activity: WorkspaceActivity,
    /// Launch id of the slot process this metadata starts, exported as `GSDV_AGENT_LAUNCH`,
    /// e.g. Some("4242-7"); None for NMK nodes and non-Agent terminals.
    pub launch_id: Option<String>,
}

impl TerminalWorkspaceMetadata {
    /// Builds terminal metadata from a full workspace without cloning UI trees.
    ///
    /// Example: workspace outline with 10k nodes -> metadata has no outline field.
    pub fn from_workspace(workspace: &WorkspaceViewData) -> Self {
        Self {
            name: workspace.name.clone(),
            path: workspace.path.clone(),
            agent_kind: workspace.agent_kind,
            agent_model: workspace.agent_model.clone(),
            agent_model_provider: workspace.agent_model_provider.clone(),
            agent_effort: workspace.agent_effort.clone(),
            agent_fast_mode: workspace.agent_fast_mode,
            agent_work_dir: workspace.agent_work_dir.clone(),
            helix_work_dir: workspace.helix_work_dir.clone(),
            agent_id: workspace.agent_id.clone(),
            session_id: workspace.session_id.clone(),
            continue_sessions: Vec::new(),
            continue_change: None,
            activity: workspace.activity,
            launch_id: None,
        }
    }

    /// Returns metadata adjusted for one subagent slot.
    ///
    /// Example: main workspace + `lint` subagent -> title becomes `workspace · lint`.
    pub fn for_subagent(&self, subagent: &SubagentViewData) -> Self {
        let mut metadata = self.clone();
        metadata.name = format!("{} · {}", metadata.name, subagent.name);
        metadata.agent_kind = subagent.agent_kind;
        metadata.agent_model = subagent.agent_model.clone();
        metadata.agent_model_provider = subagent.agent_model_provider.clone();
        metadata.agent_effort = subagent.agent_effort.clone();
        metadata.agent_fast_mode = subagent.agent_fast_mode;
        metadata.agent_work_dir = subagent.agent_work_dir.clone();
        metadata.helix_work_dir = subagent.helix_work_dir.clone();
        metadata.agent_id = subagent.agent_id.clone();
        metadata.session_id = subagent.session_id.clone();
        metadata.activity = subagent.activity;
        metadata
    }
}

/// What a new Codex session is told about the session it replaces after a provider switch:
/// the old thread ID and its rollout; of several old threads (one per earlier provider) the one
/// whose rollout changed last. Blocking (walks the sessions tree): call it only on a blocking
/// thread. A K (`change` set) gets it only when that record's last assignment is the same
/// change (O-49): its recovery summary carries the current work, and an unrelated old record
/// would only invite redoing landed work.
/// Example: ["01a25fb5-…"], None -> Some("[gsdv] 这是新会话：… rollout-…-01a25fb5-….jsonl …");
/// [] -> None; a K on c23 whose old record ends with c3's assignment -> None.
pub fn continue_note(old_sessions: &[String], change: Option<&str>) -> Option<String> {
    let found = old_sessions.iter().map(|id| {
        let rollout = crate::session_stream::codex_rollout_blocking(id);
        let modified = rollout
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .and_then(|meta| meta.modified().ok());
        (id, rollout, modified)
    });
    // The newest record wins; a thread without a rollout on disk only when none has one.
    let (old_session, rollout, _) = found.max_by_key(|(_, _, modified)| *modified)?;
    if let Some(change) = change {
        // Without a readable record there is nothing that says it was the same work.
        let record = std::fs::read_to_string(rollout.as_ref()?).ok()?;
        if crate::nmk_digest::last_assignment(&record) != Some(change) {
            return None;
        }
    }
    let rollout = rollout.map_or_else(
        || format!("~/.codex/sessions/<年>/<月>/<日>/rollout-*-{old_session}.jsonl（用 find 找）"),
        |path| path.display().to_string(),
    );
    Some(format!(
        "[gsdv] 这是新会话：provider 刚换过，之前的会话是 {old_session}，它的完整记录在 {rollout}。先读这份记录（重点看最后的部分），弄清之前在做什么、做到哪一步、还差什么，再接着做：记录里收到但还没处理完的消息（例如 [NMK] 消息里的待处理项）照样处理；已经做完的命令不要重复。"
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelixLaunchSpec {
    pub workdir: PathBuf,
    pub file: Option<PathBuf>,
    pub line: Option<usize>,
}

pub fn terminal_command(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
) -> String {
    match kind {
        TerminalSurfaceKind::Agent => workspace.agent_kind.command().to_string(),
        TerminalSurfaceKind::Workspace => workspace_terminal_command(),
        TerminalSurfaceKind::Helix => "hx".to_string(),
    }
}

/// 返回 workspace terminal 的启动命令，适用于跨平台 shell 兜底。
fn workspace_terminal_command() -> String {
    workspace_terminal_command_from_env(std::env::var_os("SHELL"), cfg!(target_os = "windows"))
}

/// 从环境变量解析 workspace terminal 命令，便于覆盖 Windows 缺 SHELL 的场景。
pub fn workspace_terminal_command_from_env(shell: Option<OsString>, is_windows: bool) -> String {
    if let Some(shell) = non_empty_os_string(shell) {
        return shell.to_string_lossy().to_string();
    }
    if is_windows {
        return "powershell".to_string();
    }
    "/bin/bash".to_string()
}

/// 过滤空环境变量，避免空 SHELL 被当成可执行程序。
fn non_empty_os_string(value: Option<OsString>) -> Option<OsString> {
    value.filter(|value| !value.as_os_str().is_empty())
}

/// Builds PTY command arguments. Example: Claude provider `work` -> `--settings …/work.json`.
pub fn terminal_args(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
    _id: u64,
    agent_launch: &AgentLaunchConfig,
    agent_session_id: Option<&str>,
) -> Result<Vec<String>> {
    match kind {
        TerminalSurfaceKind::Agent => {
            let resume_cwd = terminal_working_directory(workspace, kind);
            let mut args = agent_launch.args_for(
                workspace.agent_kind,
                agent_session_id,
                workspace.agent_model.as_deref(),
                workspace.agent_model_provider.as_deref(),
                workspace.agent_effort.as_deref(),
                workspace.agent_fast_mode,
                Some(resume_cwd.as_path()),
            );
            if workspace.agent_kind == AgentKind::Claude
                && let Some(provider) = workspace.agent_model_provider.as_deref()
            {
                let settings = crate::claude_provider::settings_arg(provider)?;
                args.extend(["--settings".to_owned(), settings]);
            }
            Ok(args)
        }
        TerminalSurfaceKind::Workspace | TerminalSurfaceKind::Helix => Ok(Vec::new()),
    }
}

pub fn terminal_working_directory(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
) -> PathBuf {
    if kind == TerminalSurfaceKind::Agent
        && let Some(work_dir) = workspace
            .agent_work_dir
            .as_ref()
            .filter(|path| path.is_dir())
    {
        return work_dir.clone();
    }
    workspace.path.clone()
}

/// Env var with the launch id of an Agent slot process, e.g. `GSDV_AGENT_LAUNCH=4242-7`.
pub const AGENT_LAUNCH_ENV: &str = "GSDV_AGENT_LAUNCH";
/// Env var Codex gives the commands its shell tool runs: the id of the thread running them.
pub const CODEX_THREAD_ID_ENV: &str = "CODEX_THREAD_ID";
/// Env var Claude gives its hooks and shell commands: the pid of that Claude process.
pub const CLAUDE_PID_ENV: &str = "CLAUDE_PID";

pub fn terminal_env(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
    network_settings: &NetworkSettings,
) -> HashMap<String, String> {
    let mut env = network_settings
        .env_vars()
        .into_iter()
        .collect::<HashMap<_, _>>();
    if let Some(gws) = data::ensure_workspace_store_dir(&workspace.path) {
        env.insert("GWS".to_string(), gws.display().to_string());
    }
    env.insert("GSDV_HOOK_ENDPOINT".to_string(), hook::app_hook_endpoint());
    // agent 要能调用 `gsdv panel` / `gsdv watch`：注入可执行文件路径，并把指向它的 shim 目录放进 PATH。
    if let Ok(exe) = std::env::current_exe() {
        env.insert("GSDV_BIN".to_string(), exe.display().to_string());
    }
    if let Some(dir) = hook::gsdv_shim_dir()
        && let Some(path) = hook::path_with_prefix(&dir, std::env::var_os("PATH").as_deref())
    {
        env.insert("PATH".to_string(), path);
    }
    // Live Panel 归属：面板挂到发起它的 workspace。
    let terminal = match kind {
        TerminalSurfaceKind::Agent => format!("agent:{}", workspace.agent_id),
        TerminalSurfaceKind::Workspace => "workspace".to_string(),
        TerminalSurfaceKind::Helix => "helix".to_string(),
    };
    env.insert(
        crate::panel::client::PANEL_SCOPE_ENV.to_string(),
        crate::panel::host::scope_value(&workspace.path, &terminal),
    );
    env.insert(
        "GSDV_WORKSPACE_DIR".to_string(),
        workspace.path.display().to_string(),
    );
    if kind == TerminalSurfaceKind::Agent {
        env.insert("GSDV_AGENT_ID".to_string(), workspace.agent_id.clone());
        // Hook reports carry it, so gsdv can tell this process from an older one of the slot.
        if let Some(launch) = &workspace.launch_id {
            env.insert(AGENT_LAUNCH_ENV.to_string(), launch.clone());
        }
        // The status hook reads these as "a CLI nested in an Agent's shell". Blank the ones
        // gsdv itself inherited (started from a Codex or Claude shell), so this Agent's own
        // hooks still count; Codex and Claude set them again for what they start.
        env.insert(CODEX_THREAD_ID_ENV.to_string(), String::new());
        env.insert(CLAUDE_PID_ENV.to_string(), String::new());
        // `gsdv spec add-step|submit` capability; the user's `ok` still has to open the turn.
        env.insert(
            crate::workspace::nmk::SPEC_TOKEN_ENV.to_string(),
            crate::workspace::nmk::spec_token(&workspace.path, &workspace.agent_id),
        );
        env.insert(
            "GSDV_AGENT_KIND".to_string(),
            workspace.agent_kind.env_name().to_string(),
        );
    }
    env
}

pub fn helix_args(spec: &HelixLaunchSpec) -> Vec<String> {
    let config_path = std::env::current_exe()
        .ok()
        .and_then(|exe| hook::write_helix_hook_config(&hook::app_hook_endpoint(), &exe).ok());
    let mut args = vec![
        "--working-dir".to_string(),
        spec.workdir.display().to_string(),
    ];
    if let Some(config_path) = config_path {
        args.push("--config".to_string());
        args.push(config_path.display().to_string());
    }
    let target = match (&spec.file, spec.line) {
        (Some(file), Some(line)) => format!("{}:{line}:1", file.display()),
        (Some(file), None) => file.display().to_string(),
        (None, _) => spec.workdir.display().to_string(),
    };
    args.push(target);
    args
}
