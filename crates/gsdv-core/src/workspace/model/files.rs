use crate::data::*;
use crate::workspace::{agent_slots::AgentSlotId, controller::WorkspaceId, terminal_host::*};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelixReusePolicy {
    /// 文件/行号明确的打开场景，必须完整目标一致才复用。
    ExactTarget,
    /// 普通 workspace 打开场景，只要求工作目录一致。
    SameWorkdir,
}

/// Unique key for a pending terminal spawn request.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalSpawnKey {
    /// Workspace that will receive the host.
    pub ws: WorkspaceId,
    /// Workspace path captured at spawn time，用于切换目录后正确归位。
    pub workspace_path: PathBuf,
    /// Terminal surface to create for that workspace.
    pub kind: TerminalSurfaceKind,
    /// Agent slot when `kind` is Agent.
    pub agent_slot: AgentSlotId,
}

#[derive(Debug)]
pub enum WorkspaceAddTaskResult {
    /// 已存在的 workspace，只需要切换过去。
    Existing {
        /// 任务启动时匹配到的 workspace。
        ws: WorkspaceId,
        /// 任务启动时匹配到的 workspace 路径。
        path: PathBuf,
    },
    /// 新 workspace 已完成磁盘侧数据加载。
    New {
        /// 需要插入 UI 状态树的 workspace。
        workspace: Box<WorkspaceViewData>,
    },
}

#[derive(Debug)]
pub enum WorkspaceDirectoryChangeTaskResult {
    /// 选择的目录就是当前 workspace 目录。
    Unchanged {
        /// 发起切换的 workspace。
        ws: WorkspaceId,
        /// 任务启动时捕获的 workspace 路径。
        old_path: PathBuf,
    },
    /// 目标目录已经在另一个 workspace 中。
    Existing {
        /// 任务启动时已在该目录的 workspace。
        ws: WorkspaceId,
        /// 已存在 workspace 在任务启动时的路径。
        path: PathBuf,
    },
    /// 目标目录已加载完成，可以刷新当前 workspace 的目录字段。
    Changed {
        /// 发起切换的 workspace。
        ws: WorkspaceId,
        /// 任务启动时捕获的旧 workspace 路径。
        old_path: PathBuf,
        /// 新目录对应的目录派生渲染状态。
        directory: Box<WorkspaceViewData>,
    },
}

#[derive(Debug)]
pub enum FileMutationResult {
    /// Markdown file creation result.
    CreateMarkdown {
        ws: WorkspaceId,
        target: PathBuf,
        result: Result<(), String>,
    },
    /// Folder creation result.
    CreateFolder {
        ws: WorkspaceId,
        result: Result<(), String>,
    },
    /// File or folder rename result.
    Rename {
        ws: WorkspaceId,
        old_relative: PathBuf,
        new_relative: PathBuf,
        result: Result<(), String>,
    },
    /// File or directory deletion result.
    DeletePath {
        ws: WorkspaceId,
        path: PathBuf,
        is_dir: bool,
        result: Result<(), String>,
    },
}

#[derive(Debug)]
pub enum FileMutationTask {
    /// Create one Markdown file with prepared body text.
    CreateMarkdown {
        ws: WorkspaceId,
        absolute_dir: PathBuf,
        absolute_file: PathBuf,
        target: PathBuf,
        content: String,
    },
    /// Create one folder.
    CreateFolder {
        ws: WorkspaceId,
        absolute_dir: PathBuf,
    },
    /// Rename one filesystem entry.
    Rename {
        ws: WorkspaceId,
        absolute: PathBuf,
        target: PathBuf,
        old_relative: PathBuf,
        new_relative: PathBuf,
    },
    /// Delete one file or directory.
    DeletePath {
        ws: WorkspaceId,
        path: PathBuf,
        absolute: PathBuf,
        is_dir: bool,
    },
}
/// 判断 Helix 打开请求是否需要启动新进程。
pub fn helix_spec_needs_spawn(
    current: Option<&HelixLaunchSpec>,
    requested: &HelixLaunchSpec,
    reuse_policy: HelixReusePolicy,
) -> bool {
    let Some(current) = current else {
        return true;
    };
    match reuse_policy {
        HelixReusePolicy::ExactTarget => current != requested,
        HelixReusePolicy::SameWorkdir => {
            // 触发条件：打开工作区 Helix。
            // 不能直接完整比较：该入口没有明确文件跳转语义。
            // 防止回归：重复打开同一 workdir 杀掉已有 Helix 编辑会话。
            current.workdir != requested.workdir
        }
    }
}

/// Detects Markdown files that should stay inside the native editor.
pub fn terminal_file_line_is_markdown(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("md"))
}
