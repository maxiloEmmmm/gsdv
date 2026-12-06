use crate::data::{self, WorkspaceActivity, WorkspaceViewData};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
/// Identifies the main agent or one named subagent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentSlotId {
    /// The workspace's original single agent.
    Main,
    /// A named secondary agent stored in the workspace sidecar.
    Subagent(String),
}

impl AgentSlotId {
    /// Converts a persisted column tab slot into the runtime slot id.
    pub fn from_column_slot(slot: &data::AgentColumnSlot) -> Self {
        match slot {
            data::AgentColumnSlot::Main => Self::Main,
            data::AgentColumnSlot::Subagent(id) => Self::Subagent(id.clone()),
        }
    }

    /// Converts this runtime slot id into the persisted column tab slot.
    pub fn to_column_slot(&self) -> data::AgentColumnSlot {
        match self {
            Self::Main => data::AgentColumnSlot::Main,
            Self::Subagent(id) => data::AgentColumnSlot::Subagent(id.clone()),
        }
    }
}

impl AgentSlotId {
    /// Returns whether this slot is the workspace main agent.
    pub fn is_main(&self) -> bool {
        matches!(self, Self::Main)
    }
}
/// Returns all agent slots that belong to one workspace.
pub fn agent_slots_for_workspace(workspace: &WorkspaceViewData) -> Vec<AgentSlotId> {
    std::iter::once(AgentSlotId::Main)
        .chain(
            workspace
                .subagents
                .iter()
                .filter(|subagent| subagent.workflow_target.is_none())
                .map(|subagent| AgentSlotId::Subagent(subagent.id.clone())),
        )
        .collect()
}

/// Collapses main and subagent state into one workspace-level activity.
pub fn workspace_effective_activity(workspace: &WorkspaceViewData) -> WorkspaceActivity {
    if workspace.activity == WorkspaceActivity::Busy
        || workspace
            .subagents
            .iter()
            .any(|subagent| subagent.activity == WorkspaceActivity::Busy)
    {
        return WorkspaceActivity::Busy;
    }
    if workspace.activity == WorkspaceActivity::Error
        || workspace
            .subagents
            .iter()
            .any(|subagent| subagent.activity == WorkspaceActivity::Error)
    {
        return WorkspaceActivity::Error;
    }
    if workspace.activity == WorkspaceActivity::Idle
        || workspace
            .subagents
            .iter()
            .any(|subagent| subagent.activity == WorkspaceActivity::Idle)
    {
        return WorkspaceActivity::Idle;
    }
    WorkspaceActivity::Unknown
}

/// 返回当前 Unix 毫秒，适用于轻量 UI 排序时间戳。
pub fn current_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or_default()
}

/// Chooses the Helix workdir for a terminal-detected file.
///
/// 触发条件：Agent 终端里的 path:line 被点击后打开 Helix。
/// 不能直接用 workspace dir：monorepo 内嵌 git repo 需要 hx LSP/搜索
/// 以文件所在 repo 为根。
/// 防止回归：文件不在 git repo 时仍能回退到当前 workspace。
pub fn terminal_file_helix_workdir(workspace_dir: &Path, file_path: &Path) -> PathBuf {
    let start = file_path.parent().unwrap_or(file_path);
    start
        .ancestors()
        .take_while(|candidate| *candidate == workspace_dir || candidate.starts_with(workspace_dir))
        .find(|candidate| candidate.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace_dir.to_path_buf())
}

/// Resolves a terminal `path:line` path against the active workspace.
pub fn resolve_terminal_file_line_path(workspace_dir: &Path, path: &Path) -> PathBuf {
    if let Some(expanded) = expand_terminal_home_path(path) {
        return expanded;
    }
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace_dir.join(path)
    }
}

/// Expands shell-style home paths before terminal files are opened.
fn expand_terminal_home_path(path: &Path) -> Option<PathBuf> {
    let value = path.to_str()?;
    let home = crate::home::home_dir()?;
    if value == "~" {
        return Some(home);
    }
    value.strip_prefix("~/").map(|rest| home.join(rest))
}
