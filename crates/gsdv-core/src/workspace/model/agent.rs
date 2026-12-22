use crate::agent::AgentKind;
use crate::data::{self, *};
use crate::workspace::agent_slots::AgentSlotId;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// Agent Busy 期间的无输出自动继续状态。
///
/// 适用场景：workspace 状态已经 Busy，但嵌入终端长时间没有新输出。
#[derive(Debug, Clone, Default)]
pub struct AgentBusyWatchdogState {
    /// 当前 Busy 周期被 UI 观察到的起点。
    pub busy_started_at: Option<Instant>,
    /// 最近一次终端内容输出的时间。
    pub last_output_at: Option<Instant>,
    /// 当前 Busy 周期是否已经发送过自动 go。
    pub auto_go_sent: bool,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct AgentStatusHookData {
    /// Agent 运行实例 id。
    pub agent_id: String,
    /// Agent 所属 workspace 绝对路径。
    pub workspace: String,
    /// Agent 当前状态字符串。
    pub status: String,
    /// 可选 session id。
    pub session_id: String,
    /// Claude `UserPromptSubmit` 的用户原文（普通 agent 的 ok 校验用）；其他事件没有。
    #[serde(default)]
    pub prompt: Option<String>,
    /// `GSDV_AGENT_LAUNCH` of the reporting process, e.g. "4242-7"; empty from a process gsdv
    /// did not launch or an older hook build.
    #[serde(default)]
    pub launch: String,
    /// The reporting Claude process and its parent, e.g. [4242, 4100]; empty for Codex and
    /// older hook builds.
    #[serde(default)]
    pub agent_pids: Vec<u32>,
}

/// `agent.files` hook payload: an agent wrote files or ended its turn.
///
/// Example: Claude Write -> `{agent_id: "a1", workspace: "/repo", paths: ["/repo/a.md"]}`; Stop -> `paths: []`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AgentFilesHookData {
    /// The reporting agent (`GSDV_AGENT_ID`), e.g. "a1"; empty from an older hook build.
    #[serde(default)]
    pub agent_id: String,
    /// Workspace the agent runs in (`GSDV_WORKSPACE_DIR`).
    #[serde(default)]
    pub workspace: PathBuf,
    /// Absolute paths the agent wrote; empty at a turn end.
    #[serde(default)]
    pub paths: Vec<PathBuf>,
}

/// Agent grid location used by the terminal context menu.
#[derive(Clone, Copy)]
pub struct AgentGridMenuContext<'a> {
    /// Row containing the right-clicked Agent terminal.
    pub row_index: usize,
    /// Column containing the right-clicked Agent terminal.
    pub column_index: usize,
    /// Stable column id used by tab move actions.
    pub column_id: &'a str,
    /// Current Agent grid snapshot used by menu state.
    pub workspace: &'a AgentSurfaceSnapshot,
    /// Other workspaces available as subagent move targets.
    pub workspace_targets: &'a [(usize, String)],
}

/// Lightweight Agent surface state copied for one UI frame.
#[derive(Debug, Clone)]
pub struct AgentSurfaceSnapshot {
    /// Workspace Agent rows rendered in the center surface.
    pub agent_rows: Vec<data::AgentRowViewData>,
    /// Focused Agent grid cell used for keyboard routing.
    pub agent_focus: Option<data::AgentFocusViewData>,
    /// Subagents available as tabs in the Agent grid.
    pub subagents: Vec<data::SubagentViewData>,
    /// Main Agent implementation shown by the main tab.
    pub agent_kind: AgentKind,
    /// Stable main Agent id used by hooks and spotlight membership.
    pub agent_id: String,
    /// Optional main Agent model override.
    pub agent_model: Option<String>,
    /// Optional main Agent model provider override.
    pub agent_model_provider: Option<String>,
    /// Optional main Agent effort override.
    pub agent_effort: Option<String>,
    /// Optional main Agent fast-mode override.
    pub agent_fast_mode: Option<bool>,
    /// Optional main Agent working directory override.
    pub agent_work_dir: Option<PathBuf>,
    /// Optional main Agent Helix lookup directory.
    pub helix_work_dir: Option<PathBuf>,
    /// Main Agent session id shown in the tab menu.
    pub session_id: Option<String>,
    /// Main Agent activity shown by tab chrome.
    pub activity: WorkspaceActivity,
}

/// One Agent shown in the cross-workspace spotlight sidebar.
#[derive(Debug, Clone)]
pub struct SpotlightAgentEntry {
    /// Current workspace vector index used by terminal host routing.
    pub workspace_index: usize,
    /// Main or subagent slot rendered on the right.
    pub slot: AgentSlotId,
    /// Stable hook id persisted as spotlight membership.
    pub agent_id: String,
    /// Persisted priority where 1 sorts before 2 and 3.
    pub spotlight_level: u8,
    /// Human-readable Agent tab title.
    pub title: String,
    /// Workspace label shown below the Agent title.
    pub workspace_name: String,
    /// Last activity received from Agent hooks.
    pub activity: WorkspaceActivity,
    /// Whether the user explicitly stopped the underlying process.
    pub manually_stopped: bool,
    /// Runtime sequence assigned when this Agent most recently stopped.
    pub stopped_order: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentTabAction {
    AddSubagentToColumn {
        column_id: String,
    },
    AddRow {
        row_index: usize,
    },
    AddColumn {
        row_index: usize,
    },
    CloseRow {
        row_index: usize,
    },
    CloseColumn {
        row_index: usize,
        column_index: usize,
    },
    CloseSubagent {
        id: String,
    },
    CollapseRow {
        row_index: usize,
    },
    CollapseOtherRows {
        row_index: usize,
    },
    CollapseColumn {
        row_index: usize,
        column_index: usize,
    },
    CollapseOtherColumns {
        row_index: usize,
        column_index: usize,
    },
    EqualizeColumns {
        row_index: usize,
    },
    EqualizeRows,
    /// 启动保留在界面中的停止态 Agent。
    Start(AgentSlotId),
    /// 立即停止 Agent 进程但保留 tab 和会话配置。
    Stop(AgentSlotId),
    /// Adds an Agent to spotlight or changes its priority level.
    SetSpotlightLevel(AgentSlotId, u8),
    /// Removes one Agent from the cross-workspace spotlight browser.
    RemoveSpotlight(AgentSlotId),
    Restart(AgentSlotId),
    Switch {
        slot: AgentSlotId,
        next_kind: AgentKind,
    },
    SetModel {
        slot: AgentSlotId,
        model: String,
    },
    SetModelProvider {
        slot: AgentSlotId,
        model_provider: String,
    },
    SetEffort {
        slot: AgentSlotId,
        effort: Option<String>,
    },
    SetFastMode {
        slot: AgentSlotId,
        fast_mode: Option<bool>,
    },
    SetWorkDir {
        slot: AgentSlotId,
        work_dir: String,
    },
    SetHelixWorkDir {
        slot: AgentSlotId,
        work_dir: String,
    },
    RenameSubagent {
        id: String,
        name: String,
    },
    CopySessionId(String),
    SetMarkdownOutlineCollapsed(bool),
    MoveSubagentLeft {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentRight {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentToHead {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentToTail {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentToLeftColumn {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToRightColumn {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToUpperRow {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToLowerRow {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToWorkspace {
        id: String,
        target_index: usize,
    },
}

/// Direction for keyboard-driven Agent grid focus movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFocusMove {
    /// Move to the previous visible column in the focused row.
    Left,
    /// Move to the next visible column in the focused row.
    Right,
    /// Move to the previous visible row, keeping the column when possible.
    Up,
    /// Move to the next visible row, keeping the column when possible.
    Down,
}

impl AgentBusyWatchdogState {
    /// 记录 Busy 周期开始，适用于 Idle/Unknown 切到 Busy 的首帧。
    pub fn start_busy(&mut self, now: Instant) {
        self.busy_started_at = Some(now);
        self.last_output_at = Some(now);
        self.auto_go_sent = false;
    }

    /// 记录终端输出，适用于 PTY Wakeup 事件被 UI 线程清理时。
    pub fn record_output(&mut self, now: Instant) {
        self.last_output_at = Some(now);
    }

    /// 重置当前周期，适用于 Agent 回到非 Busy 状态后重新计时。
    pub fn reset_idle(&mut self) {
        self.busy_started_at = None;
        self.last_output_at = None;
        self.auto_go_sent = false;
    }

    /// 判断当前 Busy 周期是否已经满足自动继续条件。
    pub fn auto_go_due(&self, now: Instant, delay: Duration) -> bool {
        let Some(busy_started_at) = self.busy_started_at else {
            return false;
        };
        let quiet_started_at = self.last_output_at.unwrap_or(busy_started_at);
        now.duration_since(busy_started_at) >= delay
            && now.duration_since(quiet_started_at) >= delay
    }

    /// 返回下一次需要唤醒 watchdog 的延迟。
    pub fn next_due_delay(&self, now: Instant, delay: Duration) -> Option<Duration> {
        if self.auto_go_sent {
            return None;
        }
        let busy_started_at = self.busy_started_at?;
        let quiet_started_at = self.last_output_at.unwrap_or(busy_started_at);
        let due_at = busy_started_at
            .checked_add(delay)
            .unwrap_or(busy_started_at)
            .max(
                quiet_started_at
                    .checked_add(delay)
                    .unwrap_or(quiet_started_at),
            );
        Some(due_at.saturating_duration_since(now))
    }
}

impl AgentSurfaceSnapshot {
    /// Copies only Agent surface fields out of a workspace.
    ///
    /// Example: workspace with large outline -> snapshot does not copy outline.
    pub fn from_workspace(workspace: &WorkspaceViewData) -> Self {
        Self {
            agent_rows: workspace.agent_rows.clone(),
            agent_focus: workspace.agent_focus,
            subagents: workspace.subagents.clone(),
            agent_kind: workspace.agent_kind,
            agent_id: workspace.agent_id.clone(),
            agent_model: workspace.agent_model.clone(),
            agent_model_provider: workspace.agent_model_provider.clone(),
            agent_effort: workspace.agent_effort.clone(),
            agent_fast_mode: workspace.agent_fast_mode,
            agent_work_dir: workspace.agent_work_dir.clone(),
            helix_work_dir: workspace.helix_work_dir.clone(),
            session_id: workspace.session_id.clone(),
            activity: workspace.activity,
        }
    }
}
