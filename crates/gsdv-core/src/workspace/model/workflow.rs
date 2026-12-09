use super::dialog::*;
use crate::data::{self};
use crate::workflow::*;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
/// 单个 Workflow Agent sidecar 的合并写入状态。
///
/// 适用场景：创建后 hook 立即补 session 时只允许顺序写盘。例：revision 1 写完再写 revision 2。
#[derive(Clone)]
pub struct WorkflowAgentSidecarSaveState {
    /// 当前 workspace 根路径快照。
    pub workspace_path: PathBuf,
    /// 最新一次请求对应的 Agent 内存快照。
    pub agents: Vec<data::SubagentViewData>,
    /// 最新快照代次。
    pub revision: u64,
    /// 该 sidecar 是否已有后台 writer 正在运行。
    pub in_flight: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
/// 左侧工作区面板的 tab。
pub enum OutlinePanelTab {
    /// 文件 outline。
    #[default]
    Outline,
    /// gsdv-spec workflow。
    Workflow,
}

/// Workflow 右键菜单产生的 Agent 动作。
#[derive(Debug, Clone)]
pub enum WorkflowAgentUiAction {
    /// 显示已有 Agent 或打开创建面板。
    Open(WorkflowSelectionTarget),
    /// 销毁目标 Agent 关联。
    Destroy(WorkflowSelectionTarget),
}

#[derive(Debug, Clone, Default)]
/// 单个 workspace 的 workflow UI 状态。
pub struct WorkflowUiState {
    /// 最近加载出的 workflow tree。
    pub tree: Option<WorkflowTree>,
    /// workflow 中被折叠的 project key。
    pub collapsed_project_keys: BTreeSet<String>,
    /// 当前是否正在后台加载 workflow tree。
    pub loading: bool,
    /// 最近一次 workflow tree 加载错误。
    pub load_error: Option<String>,
    /// 最近一次扫描得到的仓库清单（单一所有者；None 表示下次加载先扫描）。
    pub repos: Option<std::sync::Arc<crate::workspace_repos::Repos>>,
    /// 最近一次加载里每个仓库的规格来源（编辑器提交检出时用）。
    pub sources:
        std::sync::Arc<std::collections::BTreeMap<PathBuf, crate::workflow_load::SpecSource>>,
    /// 最近一次加载的不致命提示（显示在 load_error 之外的提示行）。
    pub notices: Vec<String>,
    /// 加载中又来的刷新请求：加载完再来一次（Some(true) 表示那一次要先扫描仓库）。
    pub reload_after_load: Option<bool>,
    /// 当前选中的 workflow 目标。
    pub selected: Option<WorkflowSelectionTarget>,
    /// 右侧工作台当前显示的 Workflow Agent；None 显示 Markdown。
    pub active_agent_target: Option<data::WorkflowAgentTarget>,
    /// 最近一次选中的 task 工作台目标，用于切回 workflow 时恢复上下文。
    pub last_task_surface_target: Option<WorkflowSelectionTarget>,
    /// workflow tree 加载完成后是否需要恢复 task 上下文。
    pub pending_task_restore_after_load: Option<WorkflowTargetOpenMode>,
    /// 当前 task 说明编辑器。
    pub task_editor: Option<WorkflowTaskEditor>,
    /// 当前叶子 step 片段编辑器。
    pub editor: Option<WorkflowStepEditor>,
    /// 片段保存成功后要继续打开的目标。
    pub pending_target_after_save: Option<WorkflowSelectionTarget>,
    /// 片段保存后打开目标时使用的 UI 影响范围。
    pub pending_target_after_save_mode: Option<WorkflowTargetOpenMode>,
    /// task 工作台内两个片段 pane 是否显示 Markdown preview。
    pub preview_fragments: bool,
    /// 当前 task 工作台中多选的 step 路径。
    pub selected_step_paths: BTreeSet<Vec<usize>>,
    /// Shift 范围选择的锚点 step 路径。
    pub step_selection_anchor: Option<Vec<usize>>,
    /// 多选状态所属的 task 文档路径。
    pub step_selection_task_path: Option<PathBuf>,
}
/// 递归查找指定路径的 step 节点。
pub fn workflow_step_node_at_path<'a>(
    nodes: &'a [WorkflowStepNode],
    path: &[usize],
) -> Option<&'a WorkflowStepNode> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get(*first)?;
    if rest.is_empty() {
        Some(node)
    } else {
        workflow_step_node_at_path(&node.children, rest)
    }
}

/// 将 workflow 层级拼成可复制路径。
pub fn workflow_copy_path_from_parts(parts: &[String]) -> String {
    parts.join(" > ")
}

/// 从稳定 Agent 目标恢复不含文件名的 Workflow 层级路径。
///
/// 适用场景：Agent 首次提示词不能依赖当前 UI 选择。例：Step -> `Root > project > task > step`。
pub fn workflow_agent_logical_path(
    tree: &WorkflowTree,
    target: &data::WorkflowAgentTarget,
) -> Option<String> {
    for owner in workflow_trees(tree) {
        if owner.repo_path != target.repo_path || owner.id != target.repo_id {
            continue;
        }
        let mut parts = vec![if owner.repo_path.as_os_str().is_empty() {
            "Root".to_string()
        } else {
            owner.repo_path.to_string_lossy().replace('\\', "/")
        }];
        if target.kind == data::WorkflowAgentTargetKind::Repo {
            return Some(workflow_copy_path_from_parts(&parts));
        }
        let project_id = target.project_id.as_deref()?;
        let project = owner
            .projects
            .iter()
            .find(|project| project.id == project_id)?;
        parts.push(project.label.clone());
        if target.kind == data::WorkflowAgentTargetKind::Project {
            return Some(workflow_copy_path_from_parts(&parts));
        }
        let task_id = target.task_id.as_deref()?;
        let task = project.tasks.iter().find(|task| task.id == task_id)?;
        parts.push(task.label.clone());
        if target.kind == data::WorkflowAgentTargetKind::Task {
            return Some(workflow_copy_path_from_parts(&parts));
        }
        let step_id = target.step_id.as_deref()?;
        parts.extend(workflow_step_titles_for_id(&task.steps, step_id)?);
        return Some(workflow_copy_path_from_parts(&parts));
    }
    None
}

/// 返回目标 Step 从顶层到自身的标题链。
///
/// 适用场景：Step Agent 只持久化稳定 ID。例：父子 Step -> `[父, 子]`。
pub fn workflow_step_titles_for_id(
    nodes: &[WorkflowStepNode],
    step_id: &str,
) -> Option<Vec<String>> {
    for node in nodes {
        if node.id == step_id {
            return Some(vec![node.title.clone()]);
        }
        if let Some(mut titles) = workflow_step_titles_for_id(&node.children, step_id) {
            titles.insert(0, node.title.clone());
            return Some(titles);
        }
    }
    None
}

/// 从 task 节点提取新增弹窗使用的 task key。
pub fn workflow_task_key(task: &WorkflowTaskNode) -> String {
    task.label.clone()
}

/// 计算 task 重命名后的 workspace 相对路径。
pub fn workflow_task_path_after_rename(task_path: &Path, new_key: &str) -> PathBuf {
    let task_id = task_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(|stem| {
            crate::workflow::split_stable_name(stem, crate::workflow::NODE_ID_LEN)
                .map(|(id, _)| id.to_string())
        })
        .unwrap_or_else(|| "task".to_string());
    task_path
        .parent()
        .map(|parent| parent.join(format!("{task_id}.task-{new_key}.md")))
        .unwrap_or_else(|| PathBuf::from(format!("{task_id}.task-{new_key}.md")))
}

/// 如果路径正好匹配旧路径，则改写成新路径。
pub fn rewrite_optional_exact_path(path: &mut Option<PathBuf>, old_path: &Path, new_path: &Path) {
    if path.as_deref() == Some(old_path) {
        *path = Some(new_path.to_path_buf());
    }
}

/// 如果路径位于旧前缀下，则改写成新前缀下的路径。
pub fn rewrite_optional_path_prefix(
    path: &mut Option<PathBuf>,
    old_prefix: &Path,
    new_prefix: &Path,
) {
    if let Some(next_path) = path
        .as_deref()
        .and_then(|path| rewritten_path_prefix(path, old_prefix, new_prefix))
    {
        *path = Some(next_path);
    }
}

/// 返回替换前缀后的路径。
pub fn rewritten_path_prefix(path: &Path, old_prefix: &Path, new_prefix: &Path) -> Option<PathBuf> {
    path.strip_prefix(old_prefix)
        .ok()
        .map(|suffix| new_prefix.join(suffix))
}

/// 重写 workflow selection 中的路径前缀。
pub fn rewrite_workflow_selection_prefix(
    selection: &mut Option<WorkflowSelectionTarget>,
    old_prefix: &Path,
    new_prefix: &Path,
) {
    match selection {
        Some(
            WorkflowSelectionTarget::WorkspaceRoot { root_path }
            | WorkflowSelectionTarget::Project { root_path },
        ) => {
            if let Some(next_path) = rewritten_path_prefix(root_path, old_prefix, new_prefix) {
                *root_path = next_path;
            }
        }
        Some(WorkflowSelectionTarget::Task { task_path }) => {
            if let Some(next_path) = rewritten_path_prefix(task_path, old_prefix, new_prefix) {
                *task_path = next_path;
            }
        }
        Some(WorkflowSelectionTarget::Step { task_path, .. }) => {
            if let Some(next_path) = rewritten_path_prefix(task_path, old_prefix, new_prefix) {
                *task_path = next_path;
            }
        }
        None => {}
    }
}

/// 重写 workflow selection 中的精确 task 路径。
pub fn rewrite_workflow_selection_path(
    selection: &mut Option<WorkflowSelectionTarget>,
    old_path: &Path,
    new_path: &Path,
) {
    match selection {
        Some(WorkflowSelectionTarget::Task { task_path })
        | Some(WorkflowSelectionTarget::Step { task_path, .. })
            if task_path == old_path =>
        {
            *task_path = new_path.to_path_buf();
        }
        _ => {}
    }
}

/// 清空 workflow step 多选状态。
pub fn clear_workflow_step_selection(state: &mut WorkflowUiState) {
    state.selected_step_paths.clear();
    state.step_selection_anchor = None;
    state.step_selection_task_path = None;
}

/// 将 workflow step 多选状态设置成单个 step。
pub fn set_single_workflow_step_selection(
    state: &mut WorkflowUiState,
    task_path: &Path,
    step_path: &[usize],
) {
    state.selected_step_paths.clear();
    state.selected_step_paths.insert(step_path.to_vec());
    state.step_selection_anchor = Some(step_path.to_vec());
    state.step_selection_task_path = Some(task_path.to_path_buf());
}

/// 返回 tree 中第一条 task，适用于首次切入 workflow task 工作台。
pub fn first_workflow_task_target(tree: &WorkflowTree) -> Option<WorkflowSelectionTarget> {
    workflow_tasks(tree)
        .next()
        .map(|task| WorkflowSelectionTarget::Task {
            task_path: task.path.clone(),
        })
}
