use crate::agent::AgentKind;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
}
use crate::file_sink::now_ms;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};

const HOME_OUTLINE_ROOT: &str = "~";
const HOME_OUTLINE_DIRS: [&str; 3] = [".codex", ".agents", ".claude"];
pub const BUILTIN_NO_PROXY: [&str; 2] = ["192.168.0.0/16", "127.0.0.1/8"];
pub const DEFAULT_MAX_FRAME_RATE: u16 = 30;
pub const MIN_MAX_FRAME_RATE: u16 = 5;
pub const MAX_MAX_FRAME_RATE: u16 = 120;
pub const DEFAULT_AGENT_BUSY_AUTO_GO_MINUTES: u16 = 5;
pub const MIN_AGENT_BUSY_AUTO_GO_MINUTES: u16 = 1;
pub const MAX_AGENT_BUSY_AUTO_GO_MINUTES: u16 = 120;
pub const DEFAULT_POMODORO_WORK_MINUTES: u16 = 25;
pub const DEFAULT_POMODORO_REST_MINUTES: u16 = 5;
pub const DEFAULT_POMODORO_WARNING_REMAINING_PERCENT: u8 = 20;
pub const MIN_POMODORO_MINUTES: u16 = 1;
pub const MAX_POMODORO_MINUTES: u16 = 180;
pub const MIN_POMODORO_WARNING_REMAINING_PERCENT: u8 = 1;
pub const MAX_POMODORO_WARNING_REMAINING_PERCENT: u8 = 99;
pub const DEFAULT_REMOTE_SERVER_ENABLED: bool = true;
pub const DEFAULT_REMOTE_SERVER_HOST: &str = "0.0.0.0";
/// Who may use the web page before the user sets a login of their own.
pub const DEFAULT_REMOTE_SERVER_USER: &str = "admin";
/// The password of [`DEFAULT_REMOTE_SERVER_USER`].
pub const DEFAULT_REMOTE_SERVER_PASSWORD: &str = "123123";
pub const DEFAULT_REMOTE_SERVER_PORT: u16 = 20050;
pub const MIN_REMOTE_SERVER_PORT: u16 = 1;
pub const MAX_REMOTE_SERVER_PORT: u16 = u16::MAX;
/// Fixed Codex model provider option requested by the UI.
pub const CODEX_MODEL_PROVIDER_OPENAI: &str = "openai";

static STORE_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// What an agent does, as its terminal reported it (OSC 7501). Ordered by what matters most
/// when several agents show as one.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceActivity {
    /// It cannot go on until the user answers, e.g. a permission or login dialog.
    Waiting,
    /// At work.
    Busy,
    /// Its last turn failed, e.g. a login or model error.
    Error,
    /// At rest: ready for input, or done with its last turn.
    Idle,
    /// Its process runs and has reported nothing (a CLI without OSC 7501).
    Running,
    /// No process.
    #[default]
    Unknown,
}

impl WorkspaceActivity {
    /// Whether a turn is under way, waiting for the user included.
    /// Example: Waiting -> true; Error -> false.
    pub fn in_turn(self) -> bool {
        matches!(self, Self::Busy | Self::Waiting)
    }
}

fn default_workspace_activity() -> WorkspaceActivity {
    WorkspaceActivity::Unknown
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CenterMode {
    Agent,
    Terminal,
    Editor,
    Preview,
}

#[derive(Debug, Clone)]
pub struct WorkspaceViewData {
    /// NMK settings the store keeps for this workspace (view, shared models).
    pub nmk_settings: super::nmk_model::NmkSettings,
    /// The workspace's NMK ledger, read from its `ledger.json` with the workspace.
    pub nmk_ledger: super::nmk_ledger::LedgerFile,
    /// 本地项目 Outline 面板是否折叠成 28px 恢复条。
    pub outline_panel_collapsed: bool,
    /// Whether this workspace is included when focus filtering is enabled.
    pub focused: bool,
    pub name: String,
    pub path: PathBuf,
    pub agent_kind: AgentKind,
    /// Per-workspace main agent model override.
    pub agent_model: Option<String>,
    /// Per-workspace Codex model provider override.
    pub agent_model_provider: Option<String>,
    /// Per-workspace main agent effort override.
    pub agent_effort: Option<String>,
    /// Per-workspace Codex fast-mode override.
    pub agent_fast_mode: Option<bool>,
    /// Per-workspace main agent working directory override.
    pub agent_work_dir: Option<PathBuf>,
    /// Per-workspace Helix lookup directory used for Agent output paths.
    pub helix_work_dir: Option<PathBuf>,
    pub agent_id: String,
    pub session_id: Option<String>,
    pub activity: WorkspaceActivity,
    /// Extra agent sessions that belong to this workspace.
    pub subagents: Vec<SubagentViewData>,
    /// Visible Agent rows owned by this workspace.
    pub agent_rows: Vec<AgentRowViewData>,
    /// Focused Agent row and column used for keyboard routing.
    pub agent_focus: Option<AgentFocusViewData>,
    pub center_mode: CenterMode,
    pub previous_center_mode: CenterMode,
    pub selected_file: Option<PathBuf>,
    pub outline: Vec<OutlineNode>,
    /// Workspace-local Markdown favorites shown by the outline filter.
    pub outline_favorites: BTreeSet<PathBuf>,
    /// Extra absolute directories displayed beside workspace and home roots.
    pub attached_outline_dirs: Vec<PathBuf>,
    /// 当前 workspace 内按 app 访问时间排序的 Markdown 文件。
    pub recent_markdowns: Vec<RecentMarkdownEntry>,
    /// Whether the Markdown-local outline is hidden for this workspace.
    pub markdown_outline_collapsed: bool,
    /// Workspace-scoped freeform memo shown in the notification drawer.
    pub memo: String,
}

impl WorkspaceViewData {
    /// Workflow 目标中当前 Busy 的 Agent 绑定。
    ///
    /// 适用场景：Workflow 行 Busy 冒泡的输入。例：一个 Busy Step Agent -> 迭代出它的目标。
    pub fn busy_workflow_targets(&self) -> impl Iterator<Item = &WorkflowAgentTarget> {
        self.subagents
            .iter()
            .filter(|agent| agent.activity == WorkspaceActivity::Busy)
            .filter_map(|agent| agent.workflow_target.as_ref())
    }
}

/// Persisted and runtime metadata for one visible Agent row.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AgentRowViewData {
    /// Agent columns displayed inside this row.
    #[serde(default)]
    pub columns: Vec<AgentColumnViewData>,
    /// Relative height used by the draggable multi-row layout.
    #[serde(default = "default_agent_row_height_weight")]
    pub height_weight: f32,
    /// Whether this row is collapsed into a restore strip.
    #[serde(default)]
    pub collapsed: bool,
}

/// Persisted and runtime metadata for one visible Agent column.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AgentColumnViewData {
    /// Stable id used by UI state, splitters, and dialog routing.
    pub id: String,
    /// Agent tabs displayed inside this column.
    #[serde(default)]
    pub tabs: Vec<AgentColumnSlot>,
    /// The currently selected tab in this column.
    #[serde(default)]
    pub active_slot: AgentColumnSlot,
    /// Relative width used by the draggable multi-column layout.
    #[serde(default = "default_agent_column_width_weight")]
    pub width_weight: f32,
    /// Whether this column is collapsed into a restore strip.
    #[serde(default)]
    pub collapsed: bool,
}

/// Focused Agent grid cell for keyboard and active-agent routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct AgentFocusViewData {
    /// Zero-based row index.
    pub row_index: usize,
    /// Zero-based column index inside the row.
    pub column_index: usize,
}

/// Stored identifier for a main-agent or subagent tab in one column.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentColumnSlot {
    /// The workspace's built-in primary Agent.
    Main,
    /// A named subagent stored in the workspace sidecar.
    Subagent(String),
}

impl Default for AgentColumnSlot {
    /// Uses the built-in Agent when older sidecar data has no active tab.
    fn default() -> Self {
        Self::Main
    }
}

/// 单个 workspace 内部的 Markdown 最近访问记录。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct RecentMarkdownEntry {
    /// outline tree 使用的路径。
    pub path: PathBuf,
    /// Unix epoch 毫秒级访问时间。
    pub edited_at_ms: u64,
}

/// Runtime and persisted metadata for one workspace subagent.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SubagentViewData {
    /// Stable id used for host routing and hook correlation.
    pub id: String,
    /// Human-readable tab label.
    pub name: String,
    /// Agent implementation used by this subagent.
    #[serde(default)]
    pub agent_kind: AgentKind,
    /// Per-subagent model override passed to the agent CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_model: Option<String>,
    /// Per-subagent Codex model provider override passed to the agent CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_model_provider: Option<String>,
    /// Per-subagent effort override passed to the agent CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_effort: Option<String>,
    /// Per-subagent Codex fast-mode override passed as service_tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_fast_mode: Option<bool>,
    /// Per-subagent working directory override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_work_dir: Option<PathBuf>,
    /// Per-subagent Helix lookup directory used for Agent output paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helix_work_dir: Option<PathBuf>,
    /// Stable hook id used to route status/session events.
    pub agent_id: String,
    /// Runtime session id used for resume.
    pub session_id: Option<String>,
    /// Workflow 层级关联；None 表示普通 Agent 网格 subagent。
    #[serde(skip, default)]
    pub workflow_target: Option<WorkflowAgentTarget>,
    /// Workflow sidecar 相对 workspace 的路径，仅供当前运行写回。
    #[serde(skip, default)]
    pub workflow_sidecar_path: Option<PathBuf>,
    /// 新建后是否仍需发送一次固定引导提示词。
    #[serde(default, skip_serializing_if = "is_false")]
    pub bootstrap_pending: bool,
    /// Last known runtime activity from direct Agent hook events.
    #[serde(skip, default = "default_workspace_activity")]
    pub activity: WorkspaceActivity,
}

/// Workflow Agent 绑定的层级类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowAgentTargetKind {
    /// Repo 根。
    Repo,
    /// Project 根。
    Project,
    /// Task 文档。
    Task,
    /// Task 内 Step。
    Step,
    /// NMK 投影的工作区行：每个工作区一个，没有文档。只出现在 NMK 投影里，
    /// 从不作为 `WorkflowAgentTarget` 保存。
    Workspace,
}

/// Workflow Agent 的稳定层级身份。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct WorkflowAgentTarget {
    /// 目标类型。
    pub kind: WorkflowAgentTargetKind,
    /// Repo 相对 workspace 的运行时作用域；sidecar 内不重复保存路径。
    #[serde(skip, default)]
    pub repo_path: PathBuf,
    /// Repo 四位 ID。
    pub repo_id: String,
    /// Project 四位 ID；Repo 目标为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Task 四位 ID；Repo/Project 目标为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Step 六位 ID；仅 Step 目标存在。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_id: Option<String>,
}

/// 返回布尔值是否为 false，供 serde 省略默认字段。
///
/// 适用场景：旧 sidecar 不需要写出 bootstrap_pending。例：`false -> true`。
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq)]
pub enum OutlineRootKind {
    /// Current workspace root.
    Workspace,
    /// Built-in home config root.
    Home,
    /// User-attached external directory.
    Attached,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OutlineNode {
    Root {
        root_kind: OutlineRootKind,
        key: PathBuf,
        label: String,
        expanded: bool,
        children: Vec<OutlineNode>,
    },
    Dir {
        key: PathBuf,
        label: String,
        expanded: bool,
        children: Vec<OutlineNode>,
    },
    File {
        path: PathBuf,
        label: String,
    },
}

#[derive(Debug, Clone)]
pub struct InitialGuiData {
    pub active_workspace: usize,
    pub workspaces: Vec<WorkspaceViewData>,
    /// Whether the workspace rail should start in compact mode.
    pub rail_collapsed: bool,
    /// Whether the workspace rail only shows focused workspaces.
    pub focus_filter_enabled: bool,
    /// Stable Agent ids and their persisted spotlight priority levels.
    pub spotlight_agents: BTreeMap<String, u8>,
    /// Whether spotlight follows the first Agent whenever ordering changes.
    pub spotlight_rank_mode: bool,
    /// Why the store file could not be read, with its path and the parser's line and column;
    /// the file is then kept as is and nothing is saved this session.
    pub store_error: Option<String>,
}

/// 应用界面语言，适用于全局 GUI 文案切换。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppLanguage {
    /// 英文界面，也是首次启动和旧配置的默认值。
    #[default]
    English,
    /// 简体中文界面。
    Chinese,
    /// 日文界面。
    Japanese,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NetworkSettings {
    /// Whether proxy env vars should be injected into child processes.
    pub proxy_enabled: bool,
    /// Primary proxy URL used for child processes.
    pub proxy: String,
    /// Additional no_proxy entries appended after gsdv built-ins.
    pub no_proxy: String,
    /// Whether to emit both HTTP(S) and SOCKS proxy env variants.
    pub mirror_proxy_protocol: bool,
}

/// Serialized network settings shape, used to migrate older proxy configs.
#[derive(Debug, Default, Deserialize)]
struct NetworkSettingsFile {
    /// Stored proxy switch; missing in old settings files.
    #[serde(default)]
    proxy_enabled: Option<bool>,
    /// Stored primary proxy URL.
    #[serde(default)]
    proxy: String,
    /// Stored no_proxy additions.
    #[serde(default)]
    no_proxy: String,
    /// Stored protocol mirroring switch.
    #[serde(default)]
    mirror_proxy_protocol: bool,
}

impl<'de> Deserialize<'de> for NetworkSettings {
    /// Loads network settings and keeps old non-empty proxy configs enabled.
    ///
    /// Example: `{ "proxy": "http://127.0.0.1:7890" }` -> enabled proxy.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let file = NetworkSettingsFile::deserialize(deserializer)?;
        let proxy_enabled = file
            .proxy_enabled
            .unwrap_or_else(|| !file.proxy.trim().is_empty());
        Ok(Self {
            proxy_enabled,
            proxy: file.proxy,
            no_proxy: file.no_proxy,
            mirror_proxy_protocol: file.mirror_proxy_protocol,
        })
    }
}

/// Runtime settings stored under `runtime_settings` in the store.
///
/// `remote = "Self"` turns the derives into inherent functions; the trait impls below wrap
/// them so loading migrates the old quick-reply text first.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(remote = "Self")]
pub struct RuntimeSettings {
    /// Maximum application-scheduled repaint rate in frames per second.
    #[serde(default = "default_max_frame_rate")]
    pub max_frame_rate: u16,
    /// Agent Busy 且无输出时自动发送 go 的等待分钟数。
    #[serde(default = "default_agent_busy_auto_go_minutes")]
    pub agent_busy_auto_go_minutes: u16,
    /// Whether the global pomodoro timer is enabled.
    #[serde(default = "default_pomodoro_enabled")]
    pub pomodoro_enabled: bool,
    /// Pomodoro focused work duration in minutes.
    #[serde(default = "default_pomodoro_work_minutes")]
    pub pomodoro_work_minutes: u16,
    /// Pomodoro rest duration in minutes.
    #[serde(default = "default_pomodoro_rest_minutes")]
    pub pomodoro_rest_minutes: u16,
    /// 工作剩余低于该百分比时显示哈基米预警。
    #[serde(default = "default_pomodoro_warning_remaining_percent")]
    pub pomodoro_warning_remaining_percent: u8,
    /// Agent quick replies: the only list behind the GUI right-click menu and the TUI chips.
    /// Example: `["ok", "next"]`; an empty list hides them all.
    #[serde(default = "default_agent_quick_replies")]
    pub agent_quick_replies: Vec<String>,
    /// Whether the embedded remote HTTP/WebSocket server should listen.
    #[serde(default = "default_remote_server_enabled")]
    pub remote_server_enabled: bool,
    /// Listen host for the embedded remote HTTP/WebSocket server.
    #[serde(default = "default_remote_server_host")]
    pub remote_server_host: String,
    /// Listen port for the embedded remote HTTP/WebSocket server.
    #[serde(default = "default_remote_server_port")]
    pub remote_server_port: u16,
    /// The user name the web page asks for, e.g. "admin".
    #[serde(default = "default_remote_server_user")]
    pub remote_server_user: String,
    /// Its password, e.g. "123123".
    #[serde(default = "default_remote_server_password")]
    pub remote_server_password: String,
}

impl Default for RuntimeSettings {
    /// Builds first-run runtime defaults used when the store has no settings.
    fn default() -> Self {
        Self {
            max_frame_rate: default_max_frame_rate(),
            agent_busy_auto_go_minutes: default_agent_busy_auto_go_minutes(),
            pomodoro_enabled: default_pomodoro_enabled(),
            pomodoro_work_minutes: default_pomodoro_work_minutes(),
            pomodoro_rest_minutes: default_pomodoro_rest_minutes(),
            pomodoro_warning_remaining_percent: default_pomodoro_warning_remaining_percent(),
            agent_quick_replies: default_agent_quick_replies(),
            remote_server_enabled: default_remote_server_enabled(),
            remote_server_host: default_remote_server_host(),
            remote_server_port: default_remote_server_port(),
            remote_server_user: default_remote_server_user(),
            remote_server_password: default_remote_server_password(),
        }
    }
}

impl Serialize for RuntimeSettings {
    /// Writes the current fields only; the old `agent_custom_quick_replies` is never written.
    ///
    /// Example: default settings -> `{"agent_quick_replies":["ok","next"],...}`.
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        RuntimeSettings::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for RuntimeSettings {
    /// Loads runtime settings after migrating the old custom quick-reply text.
    ///
    /// Example: `{"agent_custom_quick_replies":"go\nok"}` -> `agent_quick_replies: ["ok", "next", "go"]`.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let mut fields = serde_json::Map::<String, serde_json::Value>::deserialize(deserializer)?;
        migrate_agent_quick_replies(&mut fields);
        RuntimeSettings::deserialize(serde_json::Value::Object(fields))
            .map_err(serde::de::Error::custom)
    }
}

/// Replaces the old `agent_custom_quick_replies` text with the `agent_quick_replies` list.
/// A store that already has the list keeps it; the old field is dropped either way.
///
/// Example: no list, old text "go\n ok \n" -> list `["ok", "next", "go"]`.
fn migrate_agent_quick_replies(fields: &mut serde_json::Map<String, serde_json::Value>) {
    let legacy = fields.remove("agent_custom_quick_replies");
    if fields.contains_key("agent_quick_replies") {
        return;
    }
    let mut replies = default_agent_quick_replies();
    if let Some(serde_json::Value::String(text)) = legacy {
        for line in text.lines() {
            push_agent_quick_reply(&mut replies, line);
        }
    }
    fields.insert("agent_quick_replies".to_owned(), replies.into());
}

/// Default quick replies of a fresh store. Example: `() -> ["ok", "next"]`.
fn default_agent_quick_replies() -> Vec<String> {
    vec!["ok".to_owned(), "next".to_owned()]
}

/// Appends one trimmed single-line reply unless it is empty or already listed.
///
/// Example: `["ok"]` + " go " -> `["ok", "go"]`, true; `["ok"]` + "ok" -> unchanged, false.
fn push_agent_quick_reply(replies: &mut Vec<String>, text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.contains(['\r', '\n']) || replies.iter().any(|r| r == text) {
        return false;
    }
    replies.push(text.to_owned());
    true
}

impl RuntimeSettings {
    /// Set who may use the web page; an empty name or password takes its default, so the page is never
    /// open to everyone. Example: (" me ", "") -> "me" with "123123".
    pub fn set_remote_login(&mut self, user: &str, password: &str) {
        let or = |text: &str, default: &str| match text.trim() {
            "" => default.to_owned(),
            text => text.to_owned(),
        };
        self.remote_server_user = or(user, DEFAULT_REMOTE_SERVER_USER);
        self.remote_server_password = or(password, DEFAULT_REMOTE_SERVER_PASSWORD);
    }

    /// Adds a quick reply typed in a settings input; the GUI and the TUI share it.
    ///
    /// Example: " go " -> the list gains "go", true; "" or a duplicate -> false.
    pub fn add_agent_quick_reply(&mut self, text: &str) -> bool {
        push_agent_quick_reply(&mut self.agent_quick_replies, text)
    }

    /// Removes a quick reply by its text, presets included.
    ///
    /// Example: `["ok", "next"]` remove "ok" -> `["next"]`, true; unknown text -> false.
    pub fn remove_agent_quick_reply(&mut self, text: &str) -> bool {
        let before = self.agent_quick_replies.len();
        self.agent_quick_replies.retain(|reply| reply != text);
        self.agent_quick_replies.len() != before
    }

    /// Returns the remote listener subset used by the server lifecycle owner.
    pub fn remote_server_settings(&self) -> RemoteServerSettings {
        // While it is typed the name or password may be empty.
        let mut login = self.clone();
        login.set_remote_login(&self.remote_server_user, &self.remote_server_password);
        RemoteServerSettings {
            enabled: self.remote_server_enabled,
            host: self.remote_server_host.clone(),
            port: self.remote_server_port,
            user: login.remote_server_user,
            password: login.remote_server_password,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteServerSettings {
    /// Whether the embedded remote HTTP/WebSocket server should listen.
    pub enabled: bool,
    /// Listen host accepted by Tokio's socket address resolver.
    pub host: String,
    /// TCP listen port.
    pub port: u16,
    /// The user name the page asks for.
    pub user: String,
    /// Its password.
    pub password: String,
}

impl RemoteServerSettings {
    /// Formats the configured listener address for bind calls and UI messages.
    pub fn bind_address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

/// Returns the default upper bound for application-driven repaint requests.
fn default_max_frame_rate() -> u16 {
    DEFAULT_MAX_FRAME_RATE
}

/// Returns the default relative width for one Agent column.
fn default_agent_column_width_weight() -> f32 {
    1.0
}

/// Returns the default relative height for one Agent row.
fn default_agent_row_height_weight() -> f32 {
    1.0
}

/// 返回 Agent Busy 无输出自动继续的默认等待分钟数。
fn default_agent_busy_auto_go_minutes() -> u16 {
    DEFAULT_AGENT_BUSY_AUTO_GO_MINUTES
}

/// Returns whether the pomodoro timer is enabled for first-run settings: off, since its rest
/// overlay takes the keyboard (typing meant for an agent would be lost). A saved store keeps
/// its own value. Example: new store -> false.
fn default_pomodoro_enabled() -> bool {
    false
}

/// Returns the default focused work length for a pomodoro cycle.
fn default_pomodoro_work_minutes() -> u16 {
    DEFAULT_POMODORO_WORK_MINUTES
}

/// Returns the default rest length for a pomodoro cycle.
fn default_pomodoro_rest_minutes() -> u16 {
    DEFAULT_POMODORO_REST_MINUTES
}

/// 返回哈基米工作末段预警的默认剩余百分比。
fn default_pomodoro_warning_remaining_percent() -> u8 {
    DEFAULT_POMODORO_WARNING_REMAINING_PERCENT
}

/// Returns whether the remote server listens on first-run settings.
///
/// An isolated run (`GSDV_STORE_PATH` set: tests, demos, worktrees) defaults to off so it does not
/// fight the user's real gsdv for the default port. An explicit store setting still wins: serde
/// only calls this when the field is missing.
fn default_remote_server_enabled() -> bool {
    default_remote_server_enabled_for(env::var_os("GSDV_STORE_PATH").as_deref())
}

/// [`default_remote_server_enabled`] for a given `GSDV_STORE_PATH` value.
fn default_remote_server_enabled_for(store_path: Option<&std::ffi::OsStr>) -> bool {
    DEFAULT_REMOTE_SERVER_ENABLED && store_path.is_none_or(|path| path.is_empty())
}

/// Returns the first-run remote server listen host.
fn default_remote_server_host() -> String {
    DEFAULT_REMOTE_SERVER_HOST.to_string()
}

/// Returns the first-run remote server listen port.
fn default_remote_server_port() -> u16 {
    DEFAULT_REMOTE_SERVER_PORT
}

/// The user name of the web page at first. Example: a store without one -> "admin".
fn default_remote_server_user() -> String {
    DEFAULT_REMOTE_SERVER_USER.to_owned()
}

/// The password of the web page at first. Example: a store without one -> "123123".
fn default_remote_server_password() -> String {
    DEFAULT_REMOTE_SERVER_PASSWORD.to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FontFamilySetting {
    /// Inherits the global default font chain for a surface.
    Default,
    Monospace,
    Proportional,
    System,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FontSurfaceSettings {
    #[serde(default = "default_font_family_setting")]
    pub family: FontFamilySetting,
    #[serde(default = "default_font_size")]
    pub size: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_path: Option<String>,
    /// 主字体缺字时使用的第二系统字体。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_system_name: Option<String>,
    /// 第二系统字体路径，注册在主字体之后。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_system_path: Option<String>,
    /// The user picked the fallback in the settings; else gsdv chose it and may choose better.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fallback_picked: bool,
}

impl Default for FontSurfaceSettings {
    fn default() -> Self {
        Self {
            family: default_font_family_setting(),
            size: default_font_size(),
            system_name: None,
            system_path: None,
            fallback_system_name: None,
            fallback_system_path: None,
            fallback_picked: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FontSettings {
    /// Global font chain used when a surface chooses the default.
    #[serde(default = "default_global_font_surface_settings")]
    pub default_fonts: FontSurfaceSettings,
    /// Agent terminal font selection, or inherited default.
    #[serde(default = "default_inherited_font_surface_settings")]
    pub agent: FontSurfaceSettings,
    /// Workspace terminal font selection, or inherited default.
    #[serde(default = "default_inherited_font_surface_settings")]
    pub terminal: FontSurfaceSettings,
    /// Markdown editor font selection, or inherited default.
    #[serde(default = "default_inherited_font_surface_settings")]
    pub editor: FontSurfaceSettings,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            default_fonts: default_global_font_surface_settings(),
            agent: default_inherited_font_surface_settings(),
            terminal: default_inherited_font_surface_settings(),
            editor: default_inherited_font_surface_settings(),
        }
    }
}

/// Builds the global concrete font selection used by inherited surfaces.
fn default_global_font_surface_settings() -> FontSurfaceSettings {
    FontSurfaceSettings {
        family: FontFamilySetting::Monospace,
        ..FontSurfaceSettings::default()
    }
}

/// Builds a surface selection that inherits the global font chain.
fn default_inherited_font_surface_settings() -> FontSurfaceSettings {
    FontSurfaceSettings {
        family: FontFamilySetting::Default,
        ..FontSurfaceSettings::default()
    }
}

fn default_font_family_setting() -> FontFamilySetting {
    FontFamilySetting::Monospace
}

fn default_font_size() -> f32 {
    14.0
}

impl NetworkSettings {
    /// Returns no_proxy entries with gsdv built-ins first.
    pub fn effective_no_proxy_entries(&self) -> Vec<String> {
        let mut entries = BUILTIN_NO_PROXY
            .iter()
            .map(|entry| (*entry).to_string())
            .collect::<Vec<_>>();
        for entry in split_no_proxy_entries(&self.no_proxy) {
            if !entries.iter().any(|existing| existing == &entry) {
                entries.push(entry);
            }
        }
        entries
    }

    /// Returns the comma-joined no_proxy value for child processes.
    pub fn effective_no_proxy(&self) -> String {
        self.effective_no_proxy_entries().join(",")
    }

    /// Builds proxy-related environment variables for terminal-backed processes.
    pub fn env_vars(&self) -> Vec<(String, String)> {
        let mut env = Vec::new();
        let proxy = self.proxy.trim();
        if !self.proxy_enabled || proxy.is_empty() {
            return env;
        }
        if proxy_is_socks5(proxy) {
            env.push(("all_proxy".to_string(), proxy.to_string()));
            if self.mirror_proxy_protocol
                && let Some(http_proxy) = mirrored_http_proxy(proxy)
            {
                env.push(("http_proxy".to_string(), http_proxy.clone()));
                env.push(("https_proxy".to_string(), http_proxy));
            }
        } else {
            env.push(("http_proxy".to_string(), proxy.to_string()));
            env.push(("https_proxy".to_string(), proxy.to_string()));
            if self.mirror_proxy_protocol
                && let Some(socks_proxy) = mirrored_socks5_proxy(proxy)
            {
                env.push(("all_proxy".to_string(), socks_proxy));
            }
        }
        env.push(("no_proxy".to_string(), self.effective_no_proxy()));
        env
    }
}

/// Detects socks5 proxy URLs before building process environment.
fn proxy_is_socks5(proxy: &str) -> bool {
    proxy.to_ascii_lowercase().starts_with("socks5")
}

/// Converts a SOCKS proxy URL into its HTTP env sibling.
fn mirrored_http_proxy(proxy: &str) -> Option<String> {
    replace_proxy_scheme(proxy, &["socks5h://", "socks5://"], "http://")
}

/// Converts an HTTP(S) proxy URL into its SOCKS env sibling.
fn mirrored_socks5_proxy(proxy: &str) -> Option<String> {
    replace_proxy_scheme(proxy, &["https://", "http://"], "socks5://")
}

/// Replaces a known URL scheme without guessing bare proxy values.
fn replace_proxy_scheme(proxy: &str, schemes: &[&str], replacement: &str) -> Option<String> {
    let lower = proxy.to_ascii_lowercase();
    for scheme in schemes {
        if lower.starts_with(scheme) {
            return Some(format!("{replacement}{}", &proxy[scheme.len()..]));
        }
    }
    None
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct StoreFile {
    /// Shared next-launch defaults for every NMK workspace in this store.
    #[serde(default)]
    nmk_defaults: super::nmk_model::NmkModels,
    active: Option<usize>,
    /// A new workspace starts with the compact rail. A saved false keeps the expanded rail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rail_collapsed: Option<bool>,
    #[serde(default)]
    focus_filter_enabled: bool,
    /// Stable Agent ids mapped to priority levels 1 through 3.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    spotlight_agents: BTreeMap<String, u8>,
    /// Whether spotlight follows the first Agent whenever ordering changes.
    #[serde(default)]
    spotlight_rank_mode: bool,
    #[serde(default)]
    default_agent_kind: Option<AgentKind>,
    #[serde(default)]
    theme_mode: Option<ThemeMode>,
    #[serde(default)]
    language: AppLanguage,
    #[serde(default)]
    outline_global_favorites: BTreeSet<PathBuf>,
    #[serde(default)]
    network_settings: NetworkSettings,
    #[serde(default)]
    runtime_settings: RuntimeSettings,
    #[serde(default)]
    font_settings: FontSettings,
    #[serde(default)]
    workspaces: Vec<StoredWorkspace>,
}

#[derive(Debug, Deserialize, Serialize)]
struct StoredWorkspace {
    /// NMK settings (view, shared models); the ledger lives in its own file. An older `nmk`
    /// key is ignored and dropped by the next save.
    #[serde(default)]
    nmk_settings: super::nmk_model::NmkSettings,
    path: String,
    /// 本地 Outline 面板的 workspace 级持久折叠状态。
    #[serde(default)]
    outline_panel_collapsed: bool,
    /// Whether this workspace is marked as focused in the rail.
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    agent_kind: Option<AgentKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_model_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_fast_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_work_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    helix_work_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(default = "default_true")]
    markdown_outline_collapsed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attached_outline_dirs: Vec<PathBuf>,
}

/// Default-on boolean used for UI panels that should start collapsed.
fn default_true() -> bool {
    true
}

/// 与主 workspace store 分离保存的 subagent sidecar 数据。
#[derive(Debug, Default, Deserialize, Serialize)]
struct SubagentFile {
    /// Subagents that belong to one workspace.
    #[serde(default)]
    subagents: Vec<SubagentViewData>,
    /// Visible Agent rows for this workspace.
    #[serde(default)]
    rows: Vec<AgentRowViewData>,
    /// Focused Agent row and column.
    #[serde(default)]
    focus: Option<AgentFocusViewData>,
}

/// Sidecar payload for workspace-local outline favorites.
#[derive(Debug, Default, Deserialize, Serialize)]
struct OutlineFavoritesFile {
    /// Workspace-relative Markdown paths favorited in the outline.
    #[serde(default)]
    favorites: BTreeSet<PathBuf>,
}

/// Restore the rail from the store; an unreadable store starts empty and says why.
///
/// Example: store with workspace /a -> workspaces [/a], store_error None; store with an old
/// `"merged"` status -> workspaces [], store_error Some("…/store: unknown variant `merged` …").
pub fn load_initial_gui_data(default_agent_kind: AgentKind) -> InitialGuiData {
    let (stored, store_error) = match read_store() {
        Ok(stored) => (stored, None),
        Err(reason) => (StoreFile::default(), Some(reason)),
    };
    let workspaces = stored
        .workspaces
        .into_iter()
        .filter_map(|workspace| {
            let path = PathBuf::from(&workspace.path);
            if path.is_dir() {
                Some(build_workspace(path, workspace, default_agent_kind))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();

    let active_workspace = stored
        .active
        .filter(|index| *index < workspaces.len())
        .unwrap_or(0);
    let active_workspace = if stored.focus_filter_enabled
        && !workspaces
            .get(active_workspace)
            .is_some_and(|workspace| workspace.focused)
    {
        workspaces
            .iter()
            .position(|workspace| workspace.focused)
            .unwrap_or(active_workspace)
    } else {
        active_workspace
    };

    let mut spotlight_agents = stored.spotlight_agents;
    for level in spotlight_agents.values_mut() {
        *level = (*level).clamp(1, 3);
    }

    InitialGuiData {
        active_workspace,
        workspaces,
        rail_collapsed: stored.rail_collapsed.unwrap_or(true),
        focus_filter_enabled: stored.focus_filter_enabled,
        spotlight_agents,
        spotlight_rank_mode: stored.spotlight_rank_mode,
        store_error,
    }
}

pub fn load_default_agent_kind() -> Option<AgentKind> {
    load_store().default_agent_kind
}

pub fn load_theme_mode() -> Option<ThemeMode> {
    load_store().theme_mode
}

pub fn load_network_settings() -> NetworkSettings {
    load_store().network_settings
}

/// 读取持久化界面语言，缺省使用英文。
pub fn load_app_language() -> AppLanguage {
    load_store().language
}

/// 读取全局 outline 收藏，适用于 Home Root 下的 Markdown。
pub fn load_global_outline_favorites() -> BTreeSet<PathBuf> {
    load_store().outline_global_favorites
}

/// Load NMK defaults for all workspaces, e.g. a store without this field uses built-ins.
pub fn load_nmk_defaults() -> super::nmk_model::NmkModels {
    load_store().nmk_defaults
}

/// Read-only copy of a workspace's target branches as the running gsdv last saved them in its
/// ledger, for a separate CLI process (`gsdv spec graph`); none without a readable ledger.
/// Example: `/w` with `{"svc/a": "release/1.0"}` saved -> those branches; `/other` -> empty.
pub fn load_nmk_target_branches(workspace_path: &Path) -> super::nmk_target::TargetBranches {
    super::nmk_ledger::LedgerFile::load(&normalize_path(workspace_path))
        .get()
        .map(|ledger| ledger.branches.clone())
        .unwrap_or_default()
}

/// Loads runtime behavior knobs that affect the app shell itself.
pub fn load_runtime_settings() -> RuntimeSettings {
    sanitize_runtime_settings(load_store().runtime_settings)
}

pub fn load_font_settings() -> FontSettings {
    load_store().font_settings
}

/// Returns whether the store already contains an explicit font configuration.
pub fn has_saved_font_settings() -> bool {
    let Some(path) = gsdv_store_path() else {
        return false;
    };
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&content)
        .ok()
        .and_then(|value| value.get("font_settings").cloned())
        .is_some()
}

/// Loads the workspace memo from its standalone Markdown file.
pub fn load_workspace_memo(workspace_path: &Path) -> String {
    workspace_memo_path(workspace_path)
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// Deletes the standalone workspace memo file when a workspace is removed.
pub fn delete_workspace_memo(workspace_path: &Path) -> Result<(), String> {
    let Some(path) = workspace_memo_path(workspace_path) else {
        return Ok(());
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// 读取单个 workspace 的 app 内部最近访问 Markdown 列表。
pub fn load_workspace_recent_markdowns(workspace_path: &Path) -> Vec<RecentMarkdownEntry> {
    let Some(path) = workspace_recent_markdowns_path(workspace_path) else {
        return Vec::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<RecentMarkdownEntry>>(&content).unwrap_or_default()
}

/// 保存单个 workspace 的 app 内部最近访问 Markdown 列表。
pub fn save_workspace_recent_markdowns(
    workspace_path: &Path,
    recent: &[RecentMarkdownEntry],
) -> Result<(), String> {
    let Some(path) = workspace_recent_markdowns_path(workspace_path) else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let content = serde_json::to_string_pretty(recent).map_err(|error| error.to_string())?;
    fs::write(path, content).map_err(|error| error.to_string())
}

/// 删除 workspace 时同步删除最近访问 Markdown sidecar。
pub fn delete_workspace_recent_markdowns(workspace_path: &Path) -> Result<(), String> {
    let Some(path) = workspace_recent_markdowns_path(workspace_path) else {
        return Ok(());
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Deletes saved Markdown diff history when a workspace is removed.
pub fn delete_workspace_markdown_diffs(workspace_path: &Path) -> Result<(), String> {
    let Some(path) = workspace_markdown_diffs_dir(workspace_path) else {
        return Ok(());
    };
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Loads the workspace terminal history snapshot.
pub fn load_workspace_terminal_history(workspace_path: &Path) -> String {
    workspace_terminal_history_path(workspace_path)
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// Saves the workspace terminal history snapshot outside the JSON store.
pub fn save_workspace_terminal_history(workspace_path: &Path, history: &str) -> Result<(), String> {
    let Some(path) = workspace_terminal_history_path(workspace_path) else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(path, history).map_err(|error| error.to_string())
}

/// Deletes the workspace terminal history snapshot when a workspace is removed.
pub fn delete_workspace_terminal_history(workspace_path: &Path) -> Result<(), String> {
    let Some(path) = workspace_terminal_history_path(workspace_path) else {
        return Ok(());
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Deletes the workspace subagent sidecar when a workspace is removed.
pub fn delete_workspace_subagents(workspace_path: &Path) -> Result<(), String> {
    let Some(path) = workspace_subagents_path(workspace_path) else {
        return Ok(());
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// 返回所有 workspace 粒度数据的根目录。
pub fn workspaces_store_root() -> Option<PathBuf> {
    let store_path = gsdv_store_path()?;
    let root = store_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    Some(root.join("workspaces"))
}

/// 返回 workspace 路径对应的稳定存储目录名。
pub fn workspace_store_key(workspace_path: &Path) -> String {
    stable_path_hash(workspace_path)
}

/// 返回单个 workspace 的粒度数据目录。
pub fn workspace_store_dir(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspaces_store_root()?.join(workspace_store_key(workspace_path)))
}

/// 确保单个 workspace 粒度数据目录存在并返回路径。
pub fn ensure_workspace_store_dir(workspace_path: &Path) -> Option<PathBuf> {
    let path = workspace_store_dir(workspace_path)?;
    let _ = fs::create_dir_all(&path);
    Some(path)
}

/// Returns the sidecar file used to persist workspace subagents.
pub fn workspace_subagents_path(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspace_store_dir(workspace_path)?.join("subagents.json"))
}

/// Returns the sidecar file used to persist workspace outline favorites.
pub fn workspace_outline_favorites_path(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspace_store_dir(workspace_path)?.join("outline-favorites.json"))
}

/// 返回 workspace 最近访问 Markdown sidecar 文件。
pub fn workspace_recent_markdowns_path(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspace_store_dir(workspace_path)?.join("recent-markdowns.json"))
}

/// Returns the workspace-local directory for saved Markdown diffs.
pub fn workspace_markdown_diffs_dir(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspace_store_dir(workspace_path)?.join("markdown-diffs"))
}

/// Returns a stable hash for path-keyed workspace sidecar filenames.
pub fn stable_path_hash(path: &Path) -> String {
    format!("{:x}", stable_state_key(path))
}

/// Saves the agent a new workspace starts with, e.g. Claude.
///
/// Example: `save_default_agent_kind(Claude)` -> store `default_agent_kind: "claude"`; unreadable store -> Err.
pub fn save_default_agent_kind(agent_kind: AgentKind) -> std::io::Result<()> {
    update_store(|store| store.default_agent_kind = Some(agent_kind))
}

/// Saves the app theme.
///
/// Example: `save_theme_mode(Dark)` -> store `theme_mode: "dark"`; unreadable store -> Err.
pub fn save_theme_mode(theme_mode: ThemeMode) -> std::io::Result<()> {
    update_store(|store| store.theme_mode = Some(theme_mode))
}

/// 保存所有 workspace 共享的界面语言。
///
/// 例：`save_app_language(Chinese)` -> store `language: "chinese"`；store 读不了 -> Err。
pub fn save_app_language(language: AppLanguage) -> std::io::Result<()> {
    update_store(|store| store.language = language)
}

/// 保存全局 outline 收藏，适用于 Home Root 下的 Markdown。
///
/// 例：`{~/notes.md}` -> store `outline_global_favorites`；store 读不了 -> Err。
pub fn save_global_outline_favorites(favorites: &BTreeSet<PathBuf>) -> std::io::Result<()> {
    update_store(|store| store.outline_global_favorites = favorites.clone())
}

/// Saves the proxy settings shared by every workspace.
///
/// Example: proxy `http://p:8080` -> store `network_settings.proxy`; unreadable store -> Err.
pub fn save_network_settings(network_settings: &NetworkSettings) -> std::io::Result<()> {
    update_store(|store| store.network_settings = network_settings.clone())
}

/// Saves runtime behavior knobs shared across all workspaces.
///
/// Example: max_frame_rate 45 -> store `runtime_settings.max_frame_rate: 45`; unreadable store -> Err.
pub fn save_runtime_settings(runtime_settings: &RuntimeSettings) -> std::io::Result<()> {
    update_store(|store| {
        store.runtime_settings = sanitize_runtime_settings(runtime_settings.clone())
    })
}

/// Saves terminal, editor and preview fonts.
///
/// Example: terminal 13pt -> store `font_settings.terminal.size: 13.0`; unreadable store -> Err.
pub fn save_font_settings(font_settings: &FontSettings) -> std::io::Result<()> {
    update_store(|store| store.font_settings = font_settings.clone())
}

/// Clamps loaded runtime settings so old or edited stores cannot disable UI wakeups.
fn sanitize_runtime_settings(mut settings: RuntimeSettings) -> RuntimeSettings {
    let (user, password) = (
        std::mem::take(&mut settings.remote_server_user),
        std::mem::take(&mut settings.remote_server_password),
    );
    settings.set_remote_login(&user, &password);
    settings.max_frame_rate = settings
        .max_frame_rate
        .clamp(MIN_MAX_FRAME_RATE, MAX_MAX_FRAME_RATE);
    settings.agent_busy_auto_go_minutes = settings.agent_busy_auto_go_minutes.clamp(
        MIN_AGENT_BUSY_AUTO_GO_MINUTES,
        MAX_AGENT_BUSY_AUTO_GO_MINUTES,
    );
    settings.pomodoro_work_minutes = settings
        .pomodoro_work_minutes
        .clamp(MIN_POMODORO_MINUTES, MAX_POMODORO_MINUTES);
    settings.pomodoro_rest_minutes = settings
        .pomodoro_rest_minutes
        .clamp(MIN_POMODORO_MINUTES, MAX_POMODORO_MINUTES);
    settings.pomodoro_warning_remaining_percent =
        settings.pomodoro_warning_remaining_percent.clamp(
            MIN_POMODORO_WARNING_REMAINING_PERCENT,
            MAX_POMODORO_WARNING_REMAINING_PERCENT,
        );
    settings.remote_server_host = sanitize_remote_server_host(&settings.remote_server_host);
    settings.remote_server_port = settings
        .remote_server_port
        .clamp(MIN_REMOTE_SERVER_PORT, MAX_REMOTE_SERVER_PORT);
    settings.agent_quick_replies =
        sanitize_agent_quick_replies(std::mem::take(&mut settings.agent_quick_replies));
    settings
}

/// Normalizes the remote listen host without inventing DNS behavior.
fn sanitize_remote_server_host(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        DEFAULT_REMOTE_SERVER_HOST.to_string()
    } else {
        value.to_string()
    }
}

/// Trims quick replies and drops empty, multi-line and repeated ones, keeping order.
///
/// Example: `[" ok ", "", "ok", "go"]` -> `["ok", "go"]`.
fn sanitize_agent_quick_replies(replies: Vec<String>) -> Vec<String> {
    let mut clean = Vec::with_capacity(replies.len());
    for reply in &replies {
        push_agent_quick_reply(&mut clean, reply);
    }
    clean
}

/// Rebuilds outline data without cloning unrelated workspace UI state.
///
/// Example: large Agent rows plus outline -> returns only path, outline, selected file.
pub fn refresh_workspace_outline_parts(
    workspace_path: &Path,
    attached_outline_dirs: &[PathBuf],
    previous_outline: &[OutlineNode],
    selected_file: Option<PathBuf>,
) -> (PathBuf, Vec<OutlineNode>, Option<PathBuf>) {
    let dir_states = outline_dir_states(previous_outline);
    let outline = build_outline_with_state(workspace_path, attached_outline_dirs, dir_states);
    let selected_file = selected_file.or_else(|| first_markdown_file(&outline));
    (workspace_path.to_path_buf(), outline, selected_file)
}

/// Folders the user opened or closed while a refresh was running stay so: its result was built from
/// the tree as it was at the start. Example: `docs` opened meanwhile, `fresh` has it closed -> open.
pub(crate) fn keep_outline_states(current: &[OutlineNode], fresh: &mut [OutlineNode]) {
    /// Set the flags of `nodes` and all below. Example: {"docs": true} -> docs open.
    fn apply(nodes: &mut [OutlineNode], states: &BTreeMap<PathBuf, bool>) {
        for node in nodes {
            let (OutlineNode::Root {
                key,
                expanded,
                children,
                ..
            }
            | OutlineNode::Dir {
                key,
                expanded,
                children,
                ..
            }) = node
            else {
                continue;
            };
            *expanded = states.get(key).copied().unwrap_or(*expanded);
            apply(children, states);
        }
    }
    apply(fresh, &outline_dir_states(current));
}

pub fn new_workspace(path: PathBuf, agent_kind: AgentKind) -> WorkspaceViewData {
    build_workspace(
        path.clone(),
        StoredWorkspace {
            nmk_settings: Default::default(),
            path: path.to_string_lossy().to_string(),
            outline_panel_collapsed: false,
            focused: false,
            agent_kind: Some(agent_kind),
            agent_model: None,
            agent_model_provider: None,
            agent_effort: None,
            agent_fast_mode: None,
            agent_work_dir: None,
            helix_work_dir: None,
            agent_id: None,
            session_id: None,
            markdown_outline_collapsed: true,
            attached_outline_dirs: Vec::new(),
        },
        agent_kind,
    )
}

/// Save global edits with the same atomic snapshot as the local draft, e.g. one Save writes both.
/// Returns the finished work now in files of its own, by ledger: the ledgers may let go of it.
pub(crate) fn save_workspace_store_and_defaults(
    workspaces: &[WorkspaceViewData],
    active: usize,
    rail_collapsed: bool,
    focus_filter_enabled: bool,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_rank_mode: bool,
    closed_ledgers: &[super::nmk_ledger::LedgerWrite],
    defaults: Option<&super::nmk_model::NmkModels>,
) -> std::io::Result<Vec<super::nmk_ledger::DoneWritten>> {
    update_store(|store| {
        let existing_store = std::mem::take(store);
        *store = workspace_store_snapshot(
            existing_store,
            workspaces,
            active,
            rail_collapsed,
            focus_filter_enabled,
            spotlight_agents,
            spotlight_rank_mode,
            defaults,
        );
    })?;
    for workspace in workspaces {
        save_workspace_subagents(workspace);
        save_workspace_outline_favorites(&workspace.path, &workspace.outline_favorites);
        let _ = save_workspace_recent_markdowns(&workspace.path, &workspace.recent_markdowns);
    }
    // Each ledger the runtime changed since its last write, of open workspaces and of closed
    // ones not written yet. A failure (the first one is reported) pauses NMK; that ledger.json
    // keeps its old content (atomic rename).
    let mut result = Ok(());
    let mut done = Vec::new();
    let open = workspaces
        .iter()
        .filter_map(|workspace| workspace.nmk_ledger.unsaved());
    for write in open.chain(closed_ledgers.iter().cloned()) {
        // Finished work first: the ledger keeps it until its file is known to be there.
        let ids = write.write_done();
        let saved = write.write();
        if saved.is_ok() && !ids.is_empty() {
            done.push(super::nmk_ledger::DoneWritten {
                write: write.clone(),
                ids,
            });
        }
        if let Err(error) = saved
            && result.is_ok()
        {
            result = Err(std::io::Error::new(
                error.kind(),
                format!("{}: {error}", write.path.display()),
            ));
        }
    }
    result.map(|()| done)
}

/// The store after a workspace save: rail state and open workspaces from memory, everything
/// else (settings) kept from the file.
///
/// Example: file {theme: dark, workspaces: [a]} + open [b] -> {theme: dark, workspaces: [b]}.
#[allow(clippy::too_many_arguments)]
fn workspace_store_snapshot(
    existing_store: StoreFile,
    workspaces: &[WorkspaceViewData],
    active: usize,
    rail_collapsed: bool,
    focus_filter_enabled: bool,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_rank_mode: bool,
    defaults: Option<&super::nmk_model::NmkModels>,
) -> StoreFile {
    StoreFile {
        nmk_defaults: defaults.cloned().unwrap_or(existing_store.nmk_defaults),
        active: (!workspaces.is_empty()).then_some(active.min(workspaces.len().saturating_sub(1))),
        rail_collapsed: Some(rail_collapsed),
        focus_filter_enabled,
        spotlight_agents: spotlight_agents.clone(),
        spotlight_rank_mode,
        default_agent_kind: existing_store.default_agent_kind,
        theme_mode: existing_store.theme_mode,
        language: existing_store.language,
        outline_global_favorites: existing_store.outline_global_favorites,
        network_settings: existing_store.network_settings,
        runtime_settings: existing_store.runtime_settings,
        font_settings: existing_store.font_settings,
        workspaces: workspaces
            .iter()
            .map(|workspace| StoredWorkspace {
                nmk_settings: workspace.nmk_settings.clone(),
                path: workspace.path.to_string_lossy().to_string(),
                outline_panel_collapsed: workspace.outline_panel_collapsed,
                focused: workspace.focused,
                agent_kind: Some(workspace.agent_kind),
                agent_model: workspace.agent_model.clone(),
                agent_model_provider: normalize_stored_agent_model_provider(
                    workspace.agent_kind,
                    workspace.agent_model_provider.clone(),
                ),
                agent_effort: workspace.agent_effort.clone(),
                agent_fast_mode: normalize_stored_agent_fast_mode(
                    workspace.agent_kind,
                    workspace.agent_fast_mode,
                ),
                agent_work_dir: normalize_stored_agent_work_dir(workspace.agent_work_dir.clone()),
                helix_work_dir: normalize_stored_agent_work_dir(workspace.helix_work_dir.clone()),
                agent_id: Some(workspace.agent_id.clone()),
                session_id: workspace.session_id.clone(),
                markdown_outline_collapsed: workspace.markdown_outline_collapsed,
                attached_outline_dirs: workspace.attached_outline_dirs.clone(),
            })
            .collect(),
    }
}

/// 将 subagent 数据保存到 workspace 独立 sidecar 文件。
pub fn save_workspace_subagents(workspace: &WorkspaceViewData) {
    let Some(path) = workspace_subagents_path(&workspace.path) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = SubagentFile {
        subagents: workspace
            .subagents
            .iter()
            .filter(|subagent| subagent.workflow_target.is_none())
            .cloned()
            .collect(),
        rows: workspace.agent_rows.clone(),
        focus: workspace.agent_focus,
    };
    if let Ok(content) = serde_json::to_string_pretty(&file) {
        let _ = write_file_atomic(&path, &content);
    }
}

/// 返回清理后的 agent model 覆盖值。
fn normalize_stored_agent_model(model: Option<String>) -> Option<String> {
    model
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// 清理保存的 Agent Provider。例：Claude ` Some(" work ") ` -> `Some("work")`。
fn normalize_stored_agent_model_provider(
    kind: AgentKind,
    provider: Option<String>,
) -> Option<String> {
    if !kind.supports_model_provider() {
        return None;
    }
    provider
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// 返回清理后的 agent effort 覆盖值。
fn normalize_stored_agent_effort(kind: AgentKind, effort: Option<String>) -> Option<String> {
    effort
        .map(|value| value.trim().to_string())
        .filter(|value| kind.supports_effort(value))
}

/// 返回当前 agent 类型支持的 fast-mode 覆盖值。
fn normalize_stored_agent_fast_mode(kind: AgentKind, fast_mode: Option<bool>) -> Option<bool> {
    kind.supports_fast_mode().then_some(fast_mode).flatten()
}

pub fn normalize_stored_agent_work_dir(work_dir: Option<PathBuf>) -> Option<PathBuf> {
    work_dir
        .map(|path| normalize_path(&path))
        .filter(|path| path.is_dir())
}

/// Returns a normalized existing directory used to resolve Agent output paths for Helix.
pub fn normalize_stored_helix_work_dir(work_dir: Option<PathBuf>) -> Option<PathBuf> {
    normalize_stored_agent_work_dir(work_dir)
}

/// Reads model provider names from the user's Codex config.
pub fn load_codex_model_provider_names() -> Vec<String> {
    let Some(path) = home_dir().map(|home| home.join(".codex").join("config.toml")) else {
        return Vec::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    codex_model_provider_names_from_config(&content)
}

/// Extracts `[model_providers.<name>]` table names from Codex TOML.
pub fn codex_model_provider_names_from_config(content: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed
            .strip_prefix("[model_providers.")
            .and_then(|value| value.strip_suffix(']'))
        else {
            continue;
        };
        if rest.contains('.') || rest.trim().is_empty() {
            continue;
        }
        let name = rest.trim_matches('"').trim();
        if !name.is_empty() {
            names.insert(name.to_string());
        }
    }
    names.into_iter().collect()
}

/// 保存 workspace 级 outline 收藏。
pub fn save_workspace_outline_favorites(workspace_path: &Path, favorites: &BTreeSet<PathBuf>) {
    let Some(path) = workspace_outline_favorites_path(workspace_path) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = OutlineFavoritesFile {
        favorites: favorites.clone(),
    };
    if let Ok(content) = serde_json::to_string_pretty(&file) {
        let _ = write_file_atomic(&path, &content);
    }
}

/// Deletes the workspace outline favorites sidecar when a workspace is removed.
pub fn delete_workspace_outline_favorites(workspace_path: &Path) -> Result<(), String> {
    let Some(path) = workspace_outline_favorites_path(workspace_path) else {
        return Ok(());
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Creates a new subagent using a stable id under the workspace.
pub fn new_subagent(
    workspace_path: &Path,
    name: String,
    agent_kind: AgentKind,
    agent_model: Option<String>,
    agent_model_provider: Option<String>,
    agent_effort: Option<String>,
    agent_fast_mode: Option<bool>,
    agent_work_dir: Option<PathBuf>,
    helix_work_dir: Option<PathBuf>,
    session_id: Option<String>,
) -> SubagentViewData {
    let id = format!("sub-{}-{:x}", now_ms(), stable_state_key(Path::new(&name)));
    SubagentViewData {
        agent_id: subagent_agent_id(workspace_path, &id),
        id,
        name,
        agent_kind,
        agent_model,
        agent_model_provider: normalize_stored_agent_model_provider(
            agent_kind,
            agent_model_provider,
        ),
        agent_effort,
        agent_fast_mode: normalize_stored_agent_fast_mode(agent_kind, agent_fast_mode),
        agent_work_dir: normalize_stored_agent_work_dir(agent_work_dir),
        helix_work_dir: normalize_stored_helix_work_dir(helix_work_dir),
        session_id,
        workflow_target: None,
        workflow_sidecar_path: None,
        bootstrap_pending: false,
        activity: WorkspaceActivity::Unknown,
    }
}

/// Loads subagents persisted in the workspace sidecar.
fn load_workspace_agent_layout(
    workspace_path: &Path,
    default_agent_kind: AgentKind,
) -> (
    Vec<SubagentViewData>,
    Vec<AgentRowViewData>,
    Option<AgentFocusViewData>,
) {
    let Some(path) = workspace_subagents_path(workspace_path) else {
        return (
            Vec::new(),
            default_agent_rows(&[]),
            Some(default_agent_focus()),
        );
    };
    let Ok(content) = fs::read_to_string(path) else {
        return (
            Vec::new(),
            default_agent_rows(&[]),
            Some(default_agent_focus()),
        );
    };
    let Ok(file) = serde_json::from_str::<SubagentFile>(&content) else {
        return (
            Vec::new(),
            default_agent_rows(&[]),
            Some(default_agent_focus()),
        );
    };
    let subagents = file
        .subagents
        .into_iter()
        .filter(|subagent| !subagent.id.trim().is_empty() && !subagent.name.trim().is_empty())
        .map(|mut subagent| {
            if subagent.agent_id.trim().is_empty() {
                subagent.agent_id = subagent_agent_id(workspace_path, &subagent.id);
            }
            if !AgentKind::all().contains(&subagent.agent_kind) {
                subagent.agent_kind = default_agent_kind;
            }
            subagent.agent_model = normalize_stored_agent_model(subagent.agent_model);
            subagent.agent_model_provider = normalize_stored_agent_model_provider(
                subagent.agent_kind,
                subagent.agent_model_provider,
            );
            subagent.agent_effort =
                normalize_stored_agent_effort(subagent.agent_kind, subagent.agent_effort);
            subagent.agent_fast_mode =
                normalize_stored_agent_fast_mode(subagent.agent_kind, subagent.agent_fast_mode);
            subagent.agent_work_dir = normalize_stored_agent_work_dir(subagent.agent_work_dir);
            subagent.helix_work_dir = normalize_stored_helix_work_dir(subagent.helix_work_dir);
            subagent.activity = WorkspaceActivity::Unknown;
            subagent
        })
        .collect::<Vec<_>>();
    let (rows, focus) = normalize_agent_rows(file.rows, file.focus, &subagents);
    (subagents, rows, focus)
}

/// Builds the default single-row Agent layout: one column with Main, then every subagent.
///
/// Example: [s1] -> [row [column "main" [Main, s1]]].
fn default_agent_rows(subagents: &[SubagentViewData]) -> Vec<AgentRowViewData> {
    let mut tabs = Vec::with_capacity(subagents.len() + 1);
    tabs.push(AgentColumnSlot::Main);
    tabs.extend(
        subagents
            .iter()
            .filter(|subagent| subagent.workflow_target.is_none())
            .map(|subagent| AgentColumnSlot::Subagent(subagent.id.clone())),
    );
    vec![AgentRowViewData {
        columns: vec![AgentColumnViewData {
            id: "main".to_string(),
            tabs,
            active_slot: AgentColumnSlot::Main,
            width_weight: default_agent_column_width_weight(),
            collapsed: false,
        }],
        height_weight: default_agent_row_height_weight(),
        collapsed: false,
    }]
}

/// Returns the default focused Agent cell.
fn default_agent_focus() -> AgentFocusViewData {
    AgentFocusViewData {
        row_index: 0,
        column_index: 0,
    }
}

/// Normalizes Agent rows after loading or before saving workspace state.
pub fn normalize_agent_rows(
    rows: Vec<AgentRowViewData>,
    focus: Option<AgentFocusViewData>,
    subagents: &[SubagentViewData],
) -> (Vec<AgentRowViewData>, Option<AgentFocusViewData>) {
    let valid_subagents = subagents
        .iter()
        .filter(|subagent| subagent.workflow_target.is_none())
        .map(|subagent| subagent.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut seen_column_ids = BTreeSet::new();
    let mut seen_slots = HashSet::new();
    let mut normalized_rows = Vec::new();
    for (row_index, mut row) in rows.into_iter().enumerate() {
        if !row.height_weight.is_finite() || row.height_weight <= 0.0 {
            row.height_weight = default_agent_row_height_weight();
        }
        let mut columns = Vec::new();
        for (column_index, mut column) in row.columns.into_iter().enumerate() {
            if column.id.trim().is_empty() || !seen_column_ids.insert(column.id.clone()) {
                column.id = format!("col-{}-{:x}-{:x}", now_ms(), row_index, column_index);
            }
            column.tabs.retain(|slot| match slot {
                AgentColumnSlot::Main => true,
                AgentColumnSlot::Subagent(id) => valid_subagents.contains(id.as_str()),
            });
            column.tabs.retain(|slot| seen_slots.insert(slot.clone()));
            if !column.tabs.contains(&column.active_slot) {
                column.active_slot = column
                    .tabs
                    .first()
                    .cloned()
                    .unwrap_or(AgentColumnSlot::Main);
            }
            if !column.width_weight.is_finite() || column.width_weight <= 0.0 {
                column.width_weight = default_agent_column_width_weight();
            }
            columns.push(column);
        }
        if row_index == 0 && columns.is_empty() {
            columns.push(default_agent_rows(&[]).remove(0).columns.remove(0));
        }
        normalize_agent_column_widths(&mut columns);
        row.columns = columns;
        if !row.columns.is_empty() || row_index == 0 {
            normalized_rows.push(row);
        }
    }
    if normalized_rows.is_empty() {
        normalized_rows = default_agent_rows(subagents);
        seen_slots = normalized_rows
            .iter()
            .flat_map(|row| row.columns.iter())
            .flat_map(|column| column.tabs.iter().cloned())
            .collect();
    }
    for subagent in subagents
        .iter()
        .filter(|subagent| subagent.workflow_target.is_none())
    {
        let slot = AgentColumnSlot::Subagent(subagent.id.clone());
        if seen_slots.insert(slot.clone()) {
            normalized_rows[0].columns[0].tabs.push(slot);
        }
    }
    if seen_slots.insert(AgentColumnSlot::Main) {
        normalized_rows[0].columns[0]
            .tabs
            .insert(0, AgentColumnSlot::Main);
    }
    normalize_agent_column_widths(&mut normalized_rows[0].columns);
    normalize_agent_row_heights(&mut normalized_rows);
    let focus = normalize_agent_focus_for_rows(focus, &normalized_rows);
    (normalized_rows, focus)
}

/// Keeps Agent column width weights positive and normalized.
pub fn normalize_agent_column_widths(columns: &mut [AgentColumnViewData]) {
    panegrid::normalize_column_weights(columns);
}

/// Keeps Agent row height weights positive and normalized.
pub fn normalize_agent_row_heights(rows: &mut [AgentRowViewData]) {
    panegrid::normalize_row_weights(rows);
}

/// Clamps focus to a visible Agent cell, returning none when all cells are folded.
pub fn normalize_agent_focus_for_rows(
    focus: Option<AgentFocusViewData>,
    rows: &[AgentRowViewData],
) -> Option<AgentFocusViewData> {
    panegrid::normalize_focus(rows, focus.map(Into::into)).map(Into::into)
}

/// 第一个未折叠的 Agent pane。
pub fn first_visible_agent_focus(rows: &[AgentRowViewData]) -> Option<AgentFocusViewData> {
    panegrid::first_visible(rows).map(Into::into)
}

impl From<AgentFocusViewData> for panegrid::GridPos {
    fn from(focus: AgentFocusViewData) -> Self {
        Self {
            row: focus.row_index,
            column: focus.column_index,
        }
    }
}

impl From<panegrid::GridPos> for AgentFocusViewData {
    fn from(pos: panegrid::GridPos) -> Self {
        Self {
            row_index: pos.row,
            column_index: pos.column,
        }
    }
}

impl panegrid::GridColumn for AgentColumnViewData {
    fn width_weight(&self) -> f32 {
        self.width_weight
    }
    fn set_width_weight(&mut self, weight: f32) {
        self.width_weight = weight;
    }
    fn collapsed(&self) -> bool {
        self.collapsed
    }
    fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }
}

impl panegrid::GridRow for AgentRowViewData {
    type Column = AgentColumnViewData;
    fn columns(&self) -> &[AgentColumnViewData] {
        &self.columns
    }
    fn columns_mut(&mut self) -> &mut [AgentColumnViewData] {
        &mut self.columns
    }
    fn height_weight(&self) -> f32 {
        self.height_weight
    }
    fn set_height_weight(&mut self, weight: f32) {
        self.height_weight = weight;
    }
    fn collapsed(&self) -> bool {
        self.collapsed
    }
    fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }
}

/// 读取 workspace 级 outline 收藏。
fn load_workspace_outline_favorites(workspace_path: &Path) -> BTreeSet<PathBuf> {
    let Some(path) = workspace_outline_favorites_path(workspace_path) else {
        return BTreeSet::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return BTreeSet::new();
    };
    serde_json::from_str::<OutlineFavoritesFile>(&content)
        .map(|file| file.favorites)
        .unwrap_or_default()
}

fn split_no_proxy_entries(value: &str) -> impl Iterator<Item = String> + '_ {
    value
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter(|entry| !BUILTIN_NO_PROXY.contains(entry))
        .map(str::to_string)
}

fn build_workspace(
    path: PathBuf,
    stored: StoredWorkspace,
    default_agent_kind: AgentKind,
) -> WorkspaceViewData {
    let agent_kind = stored.agent_kind.unwrap_or(default_agent_kind);
    let agent_id = stored.agent_id.unwrap_or_else(|| new_agent_id(&path));
    let attached_outline_dirs = normalize_attached_outline_dirs(stored.attached_outline_dirs);
    let outline = build_outline(&path, &attached_outline_dirs);
    let selected_file = first_markdown_file(&outline);
    let session_id = stored.session_id.clone();
    let memo = load_workspace_memo(&path);
    let outline_favorites = load_workspace_outline_favorites(&path);
    let recent_markdowns = load_workspace_recent_markdowns(&path);
    let (subagents, mut agent_rows, mut agent_focus) =
        load_workspace_agent_layout(&path, agent_kind);
    (agent_rows, agent_focus) = normalize_agent_rows(agent_rows, agent_focus, &subagents);

    WorkspaceViewData {
        nmk_ledger: super::nmk_ledger::LedgerFile::load(&path),
        nmk_settings: stored.nmk_settings,
        outline_panel_collapsed: stored.outline_panel_collapsed,
        focused: stored.focused,
        name: workspace_name(&path),
        path,
        agent_kind,
        agent_model: normalize_stored_agent_model(stored.agent_model),
        agent_model_provider: normalize_stored_agent_model_provider(
            agent_kind,
            stored.agent_model_provider,
        ),
        agent_effort: normalize_stored_agent_effort(agent_kind, stored.agent_effort),
        agent_fast_mode: normalize_stored_agent_fast_mode(agent_kind, stored.agent_fast_mode),
        agent_work_dir: normalize_stored_agent_work_dir(stored.agent_work_dir),
        helix_work_dir: normalize_stored_helix_work_dir(stored.helix_work_dir),
        agent_id,
        session_id,
        activity: WorkspaceActivity::Unknown,
        subagents,
        agent_rows,
        agent_focus,
        center_mode: CenterMode::Agent,
        previous_center_mode: CenterMode::Agent,
        selected_file,
        outline,
        outline_favorites,
        attached_outline_dirs,
        recent_markdowns,
        markdown_outline_collapsed: stored.markdown_outline_collapsed,
        memo,
    }
}

/// Builds the initial visible outline tree for one workspace.
///
/// Example: root with `README.md` -> workspace root containing that file.
fn build_outline(project_root: &Path, attached_outline_dirs: &[PathBuf]) -> Vec<OutlineNode> {
    build_outline_with_state(
        project_root,
        attached_outline_dirs,
        default_outline_dir_states(project_root, attached_outline_dirs),
    )
}

/// Builds an outline while preserving visible directory expansion state.
///
/// Example: `{ "src": false }` -> `src` is kept visible with empty children.
fn build_outline_with_state(
    project_root: &Path,
    attached_outline_dirs: &[PathBuf],
    dir_states: BTreeMap<PathBuf, bool>,
) -> Vec<OutlineNode> {
    let mut nodes = Vec::new();
    let workspace_expanded = outline_dir_expanded(&dir_states, Path::new(""));
    let workspace_children = if workspace_expanded {
        build_workspace_children(project_root, project_root, PathBuf::new(), &dir_states)
    } else {
        Vec::new()
    };
    nodes.push(OutlineNode::Root {
        root_kind: OutlineRootKind::Workspace,
        key: PathBuf::new(),
        label: format!("{} (Workspace Root)", workspace_name(project_root)),
        expanded: workspace_expanded,
        children: workspace_children,
    });

    if let Some(home) = home_dir() {
        let home_key = PathBuf::from(HOME_OUTLINE_ROOT);
        let home_expanded = outline_dir_expanded(&dir_states, &home_key);
        let home_children = if home_expanded {
            build_home_children(&home, &dir_states)
        } else {
            Vec::new()
        };
        if dir_states.contains_key(&home_key) || !home_children.is_empty() {
            nodes.push(OutlineNode::Root {
                root_kind: OutlineRootKind::Home,
                expanded: home_expanded,
                key: home_key,
                label: "~ (Home Root)".to_string(),
                children: home_children,
            });
        }
    }

    for dir in attached_outline_dirs {
        if !dir.is_dir() {
            continue;
        }
        let root_expanded = outline_dir_expanded(&dir_states, dir);
        let children = if root_expanded {
            build_attached_dir_children(dir, &dir_states)
        } else {
            Vec::new()
        };
        nodes.push(OutlineNode::Root {
            root_kind: OutlineRootKind::Attached,
            expanded: root_expanded,
            key: dir.clone(),
            label: format!("{} (Attached Root)", attached_outline_label(dir)),
            children,
        });
    }

    nodes
}

/// Returns visible directory keys and their current expanded state.
///
/// Example: expanded `src` -> map entry `src: true`.
fn outline_dir_states(nodes: &[OutlineNode]) -> BTreeMap<PathBuf, bool> {
    let mut states = BTreeMap::new();
    collect_outline_dir_states(nodes, &mut states);
    states
}

/// Recursively collects only nodes already visible in the outline tree.
///
/// Example: hidden child nodes -> no entries are inserted for them.
fn collect_outline_dir_states(nodes: &[OutlineNode], states: &mut BTreeMap<PathBuf, bool>) {
    for node in nodes {
        match node {
            OutlineNode::Root {
                key,
                expanded: is_expanded,
                children,
                ..
            }
            | OutlineNode::Dir {
                key,
                expanded: is_expanded,
                children,
                ..
            } => {
                states.insert(key.clone(), *is_expanded);
                collect_outline_dir_states(children, states);
            }
            OutlineNode::File { .. } => {}
        }
    }
}

/// Returns a visible directory's stored expansion flag.
///
/// Example: missing key -> `false`.
fn outline_dir_expanded(states: &BTreeMap<PathBuf, bool>, key: &Path) -> bool {
    states.get(key).copied().unwrap_or(false)
}

/// Builds visible Markdown nodes directly under one workspace directory.
///
/// Example: collapsed `src` -> `src` node with no scanned descendants.
fn build_workspace_children(
    project_root: &Path,
    current_dir: &Path,
    relative_dir: PathBuf,
    dir_states: &BTreeMap<PathBuf, bool>,
) -> Vec<OutlineNode> {
    let Ok(entries) = fs::read_dir(current_dir) else {
        return Vec::new();
    };
    let mut entries = entries.filter_map(|entry| entry.ok()).collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());

    let mut nodes = Vec::new();
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if should_skip_outline_dir(current_dir, &name) {
                continue;
            }
            let child_relative = relative_dir.join(&name);
            let is_expanded = outline_dir_expanded(dir_states, &child_relative);
            // 触发条件：文件监听刷新 outline 时遇到折叠目录。
            // 不能递归探测：大仓库会把不可见路径也装进 tree。
            // 防止刷新后残留途径目录和不可见文件节点。
            let children = if is_expanded {
                build_workspace_children(project_root, &path, child_relative.clone(), dir_states)
            } else {
                Vec::new()
            };
            nodes.push(OutlineNode::Dir {
                key: child_relative,
                label: name,
                expanded: is_expanded,
                children,
            });
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            let relative = path
                .strip_prefix(project_root)
                .map(Path::to_path_buf)
                .unwrap_or(path.clone());
            nodes.push(OutlineNode::File {
                path: relative,
                label: name,
            });
        }
    }
    nodes
}

/// Builds visible Markdown nodes under the configured home outline root.
///
/// Example: collapsed `~/.codex` -> `~/.codex` node with empty children.
fn build_home_children(home: &Path, dir_states: &BTreeMap<PathBuf, bool>) -> Vec<OutlineNode> {
    let mut children = Vec::new();
    let mut root_markdowns = fs::read_dir(home)
        .ok()
        .into_iter()
        .flat_map(|entries| entries.filter_map(|entry| entry.ok()))
        .filter_map(|entry| {
            let path = entry.path();
            entry
                .file_type()
                .ok()
                .filter(|file_type| file_type.is_file())?;
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
                .then_some(path)
        })
        .collect::<Vec<_>>();
    root_markdowns.sort();
    for path in root_markdowns {
        let Some(label) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let label = label.to_string();
        children.push(OutlineNode::File { path, label });
    }

    for dir_name in HOME_OUTLINE_DIRS {
        let dir = home.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        let key = PathBuf::from(HOME_OUTLINE_ROOT).join(dir_name);
        let is_expanded = outline_dir_expanded(dir_states, &key);
        // Trigger: status/outline refresh keeps home roots visible.
        // Why not probe recursively: ~/.codex and peers can be very large.
        // Prevents: a closed home outline section from scanning all sessions.
        let dir_children = if is_expanded {
            build_home_dir_children(&dir, key.clone(), dir_states)
        } else {
            Vec::new()
        };
        children.push(OutlineNode::Dir {
            key,
            label: dir_name.to_string(),
            expanded: is_expanded,
            children: dir_children,
        });
    }

    children
}

/// Builds visible Markdown nodes inside an expanded home outline directory.
///
/// Example: collapsed nested dir -> nested dir is listed without descendants.
fn build_home_dir_children(
    current_dir: &Path,
    key_dir: PathBuf,
    dir_states: &BTreeMap<PathBuf, bool>,
) -> Vec<OutlineNode> {
    let Ok(entries) = fs::read_dir(current_dir) else {
        return Vec::new();
    };
    let mut entries = entries.filter_map(|entry| entry.ok()).collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());

    let mut nodes = Vec::new();
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if should_skip_outline_dir(current_dir, &name) {
                continue;
            }
            let child_key = key_dir.join(&name);
            let is_expanded = outline_dir_expanded(dir_states, &child_key);
            // Trigger: home outline directories are refreshed periodically.
            // Why not recurse collapsed dirs: agent session folders fan out.
            // Prevents: closed outline branches from dominating allocations.
            let children = if is_expanded {
                build_home_dir_children(&path, child_key.clone(), dir_states)
            } else {
                Vec::new()
            };
            nodes.push(OutlineNode::Dir {
                key: child_key,
                label: name,
                expanded: is_expanded,
                children,
            });
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            nodes.push(OutlineNode::File { path, label: name });
        }
    }
    nodes
}

/// Builds visible Markdown nodes under an attached absolute directory.
///
/// Example: collapsed attached child -> child node with no scanned descendants.
fn build_attached_dir_children(
    current_dir: &Path,
    dir_states: &BTreeMap<PathBuf, bool>,
) -> Vec<OutlineNode> {
    let Ok(entries) = fs::read_dir(current_dir) else {
        return Vec::new();
    };
    let mut entries = entries.filter_map(|entry| entry.ok()).collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());

    let mut nodes = Vec::new();
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if should_skip_outline_dir(current_dir, &name) {
                continue;
            }
            let is_expanded = outline_dir_expanded(dir_states, &path);
            let children = if is_expanded {
                build_attached_dir_children(&path, dir_states)
            } else {
                Vec::new()
            };
            nodes.push(OutlineNode::Dir {
                key: path.clone(),
                label: name,
                expanded: is_expanded,
                children,
            });
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            nodes.push(OutlineNode::File { path, label: name });
        }
    }
    nodes
}

fn first_markdown_file(nodes: &[OutlineNode]) -> Option<PathBuf> {
    for node in nodes {
        match node {
            OutlineNode::Root { children, .. } | OutlineNode::Dir { children, .. } => {
                if let Some(path) = first_markdown_file(children) {
                    return Some(path);
                }
            }
            OutlineNode::File { path, .. } => return Some(path.clone()),
        }
    }
    None
}

/// Returns the startup expansion map used before the user changes outline state.
///
/// Example: workspace first-level dirs -> inserted as expanded.
fn default_outline_dir_states(
    root: &Path,
    attached_outline_dirs: &[PathBuf],
) -> BTreeMap<PathBuf, bool> {
    let mut states = BTreeMap::new();
    states.insert(PathBuf::new(), true);
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.filter_map(|entry| entry.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if entry
                .file_type()
                .map(|file_type| file_type.is_dir())
                .unwrap_or(false)
                && !should_skip_outline_dir(root, &name)
            {
                states.insert(PathBuf::from(name), true);
            }
        }
    }
    states.insert(PathBuf::from(HOME_OUTLINE_ROOT), true);
    for dir_name in HOME_OUTLINE_DIRS {
        states.insert(PathBuf::from(HOME_OUTLINE_ROOT).join(dir_name), true);
    }
    for dir in attached_outline_dirs {
        states.insert(dir.clone(), true);
    }
    states
}

/// Returns a compact label for an attached outline root.
fn attached_outline_label(dir: &Path) -> String {
    dir.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| dir.to_string_lossy().to_string())
}

pub fn normalize_attached_outline_dir(path: PathBuf) -> Option<PathBuf> {
    let path = normalize_path(&path);
    path.is_dir().then_some(path)
}

fn normalize_attached_outline_dirs(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::new();
    for path in paths {
        let Some(path) = normalize_attached_outline_dir(path) else {
            continue;
        };
        if seen.insert(path.clone()) {
            normalized.push(path);
        }
    }
    normalized
}

fn should_skip_outline_dir(parent: &Path, dir_name: &str) -> bool {
    if matches!(
        dir_name,
        ".git"
            | ".hg"
            | ".svn"
            | ".jj"
            | ".idea"
            | ".vscode"
            | ".direnv"
            | ".cache"
            | ".pnpm-store"
            | ".yarn"
            | ".npm"
            | ".next"
            | ".nx"
            | ".nuxt"
            | ".svelte-kit"
            | ".parcel-cache"
            | ".turbo"
            | ".terraform"
            | ".terraform.d"
            | ".serverless"
            | ".aws-sam"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".tox"
            | ".venv"
            | "venv"
            | "vendor"
            | "dist"
            | "build"
            | "coverage"
    ) {
        return true;
    }
    match dir_name {
        "target" => parent.join("Cargo.toml").is_file(),
        "node_modules" => parent.join("package.json").is_file(),
        _ => false,
    }
}

/// 返回 workspace 路径末尾最多两段作为紧凑名称。
///
/// 适用场景：Local Rail 与 Remote Outline 共享命名。例：`/a/b/c` -> `b/c`。
pub fn workspace_name(project_dir: &Path) -> String {
    let mut segments = project_dir
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();
    match segments.len() {
        0 => "workspace".to_string(),
        1 => segments[0].to_string(),
        _ => {
            let tail = segments.split_off(segments.len() - 2);
            tail.join("/")
        }
    }
}

fn new_agent_id(project_dir: &Path) -> String {
    format!("gsdv-{:x}", stable_state_key(project_dir))
}

/// Builds a stable hook id for a workspace subagent.
fn subagent_agent_id(project_dir: &Path, subagent_id: &str) -> String {
    format!("{}-{subagent_id}", new_agent_id(project_dir))
}

/// 路径的持久哈希：canonical 路径文本 + `0xFF` 的 SipHash-1-3（key 0,0）。
///
/// 与 Rust 1.x 的 `DefaultHasher` 对 `str` 的结果逐位相同（已有 `~/.gsdv/workspaces/<h>`
/// 目录名由它生成），但不随 std 版本变化。例：`/nonexistent/gsdv/ws` -> `0xe242cc1f8d488805`。
fn stable_state_key(path: &Path) -> u64 {
    let mut hasher = siphasher::sip::SipHasher13::new_with_keys(0, 0);
    hasher.write(normalize_path(path).to_string_lossy().as_bytes());
    // `str::hash` 的前缀无歧义终止字节。
    hasher.write(&[0xFF]);
    hasher.finish()
}

/// Read the store for a getter: an unreadable file (see [`read_store`]) gives defaults and is
/// logged once per path; writes never use this, they go through [`update_store`].
///
/// Example: store `{"theme_mode":"dark"}` -> theme Dark; `{"active":"first"}` -> defaults.
fn load_store() -> StoreFile {
    read_store().unwrap_or_default()
}

/// Strictly read the store file: a missing path or file, or one holding only whitespace, is an
/// empty store; any other read or parse failure is Err with the path and the parser's reason
/// (line and column), logged once per path for the process.
///
/// Example: `{"workspaces":[{"path":` -> Err("…/store: EOF while parsing a value at line 1 column 28").
fn read_store() -> Result<StoreFile, String> {
    let Some(path) = gsdv_store_path() else {
        return Ok(StoreFile::default());
    };
    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(StoreFile::default());
        }
        Err(error) => return Err(store_unreadable(&path, &error.to_string())),
    };
    if content.trim().is_empty() {
        return Ok(StoreFile::default());
    }
    serde_json::from_str(&content).map_err(|error| store_unreadable(&path, &error.to_string()))
}

/// Format why the store cannot be read and log it once per path for the process.
///
/// Example: (~/.gsdv/store, "unknown variant `merged` … at line 3 column 20") ->
/// "~/.gsdv/store: unknown variant `merged` … at line 3 column 20".
fn store_unreadable(path: &Path, reason: &str) -> String {
    static LOGGED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    let message = format!("{}: {reason}", path.display());
    let first = LOGGED
        .lock()
        .map(|mut logged| {
            logged
                .get_or_insert_with(HashSet::new)
                .insert(path.to_path_buf())
        })
        .unwrap_or(false);
    if first {
        log::error!("store unreadable, kept as is and never saved this session: {message}");
    }
    message
}

/// The only writer of the store file: read it strictly, apply `edit`, write it atomically.
/// A file that cannot be read is left byte-for-byte untouched and the edit is refused, so no
/// save can put defaults over a store this version does not understand.
///
/// Example: theme save on a store with an old `"merged"` ledger status -> Err(reason), file unchanged.
fn update_store(edit: impl FnOnce(&mut StoreFile)) -> std::io::Result<()> {
    let _guard = store_write_guard();
    let path = gsdv_store_path()
        .ok_or_else(|| std::io::Error::other("workspace store path unavailable"))?;
    let mut store = read_store().map_err(std::io::Error::other)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    edit(&mut store);
    let content = serde_json::to_string_pretty(&store).map_err(std::io::Error::other)?;
    write_file_atomic(&path, &content)
}

/// 原子写文件：写同目录临时文件、fsync 后 rename 覆盖。
///
/// 直接 `fs::write` 会先截断再写：进程被杀、磁盘满或另一个 gsdv 进程同时读时会得到半截
/// JSON，而 [`load_store`] 解析失败就回退默认值，下一次保存便把所有 workspace 与设置清空。
/// 目标文件被设成只读时尊重它，返回 `PermissionDenied` 而不是用 rename 绕过。
/// 例：`(store, "{..}")` -> store 要么是旧内容、要么是完整新内容。
pub fn write_file_atomic(path: &Path, content: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if fs::metadata(path).is_ok_and(|meta| meta.permissions().readonly()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} is read-only", path.display()),
        ));
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let seq = NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.tmp-{}-{seq}", std::process::id()));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(content.as_ref())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Serializes whole-store read-modify-write updates inside the app process.
///
/// 触发条件：settings 保存和 workspace 保存都在后台线程里执行。
/// 不能只靠各保存函数保留未知字段：两个线程会基于旧 store 交叉写回。
/// 防止回归：后完成的 workspace 保存不再覆盖刚写入的设置。
fn store_write_guard() -> std::sync::MutexGuard<'static, ()> {
    STORE_WRITE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .expect("store write lock should not be poisoned")
}

fn normalize_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn home_dir() -> Option<PathBuf> {
    crate::home::home_dir()
}

/// Whether this process may fall back to `~/.gsdv/store` when `GSDV_STORE_PATH` is unset.
///
/// Only the production entrypoints turn it on ([`enable_home_store`]). Test binaries never run
/// those `main`s, so a bare `cargo test` never reads or writes the user's real store, and an
/// `--all-targets` build cannot change what the shipped binary reads (no cargo feature involved).
static HOME_STORE_ENABLED: AtomicBool = AtomicBool::new(false);

/// Lets the store fall back to `~/.gsdv/store`; call first thing in a production `main`.
///
/// Example: `gsdv` main -> later `gsdv_store_path()` without `GSDV_STORE_PATH` -> `~/.gsdv/store`.
pub fn enable_home_store() {
    HOME_STORE_ENABLED.store(true, Ordering::Relaxed);
}

/// User-level `~/.gsdv` directory, only once [`enable_home_store`] ran.
///
/// Example: production main -> `Some(~/.gsdv)`; a bare `cargo test` -> `None`, so nothing under
/// the user's real `~/.gsdv` (NMK ledgers, Claude profiles, extra tools) is read or written.
pub fn home_gsdv_dir() -> Option<PathBuf> {
    if !HOME_STORE_ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    home_dir().map(|home| home.join(".gsdv"))
}

/// Store file of this process, e.g. `GSDV_STORE_PATH=/t/store` -> `/t/store`.
///
/// Without `GSDV_STORE_PATH`: `~/.gsdv/store` after [`enable_home_store`], otherwise `None`
/// (tests: nothing is read or persisted unless the test sets `GSDV_STORE_PATH`).
pub fn gsdv_store_path() -> Option<PathBuf> {
    env::var_os("GSDV_STORE_PATH")
        .map(PathBuf::from)
        .or_else(|| home_gsdv_dir().map(|dir| dir.join("store")))
}

/// Returns the standalone Markdown file used for a workspace memo.
pub fn workspace_memo_path(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspace_store_dir(workspace_path)?.join("memo.md"))
}

/// Returns the standalone text file used for workspace terminal history.
pub fn workspace_terminal_history_path(workspace_path: &Path) -> Option<PathBuf> {
    Some(workspace_store_dir(workspace_path)?.join("terminal.txt"))
}

#[cfg(test)]
#[path = "data_test.rs"]
pub(crate) mod data_test;
