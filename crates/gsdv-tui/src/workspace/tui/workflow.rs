//! TUI 只读 Workflow 浏览器与轻量 Markdown 渲染。

use super::*;
use crate::workspace::workflow::workflow_step_node_at_path;
use std::borrow::Cow;

/// TUI Workflow 浏览器的持久帧状态。
///
/// 适用场景：在 Agent 与 Workflow 视图间切换。示例：重新打开同一 workspace -> 保留选择。
#[derive(Debug, Clone, Default)]
pub(super) struct WorkflowBrowser {
    /// 当前浏览的 workspace。
    pub workspace: Option<WorkspaceId>,
    /// 当前右侧预览目标。
    pub selected: Option<WorkflowSelectionTarget>,
    /// 右侧 Markdown 首个可见行。
    pub content_scroll: usize,
    /// task 说明 Markdown 首个可见行。
    pub task_scroll: usize,
    /// step tree 首个可见行。
    pub step_tree_scroll: usize,
    /// step 说明 Markdown 首个可见行。
    pub step_content_scroll: usize,
}

/// 让浏览器跟随当前 workspace，并在 tree 首次到达时选择 root。
///
/// 适用场景：异步 WorkflowTreeLoaded 到达。示例：None -> 选中 root.md。
pub(super) fn sync_browser(
    browser: &mut WorkflowBrowser,
    ws: WorkspaceId,
    tree: Option<&WorkflowTree>,
) {
    if browser.workspace != Some(ws) {
        *browser = WorkflowBrowser {
            workspace: Some(ws),
            ..WorkflowBrowser::default()
        };
    }
    let Some(tree) = tree else {
        return;
    };
    let selection_exists = selected_markdown(tree, browser.selected.as_ref()).is_some();
    if !selection_exists {
        // 虚拟根（工作区根没有规格）不可选：取第一个有规格的仓库。
        browser.selected = workflow_trees_for_display(tree).first().map(|repo| {
            WorkflowSelectionTarget::WorkspaceRoot {
                root_path: repo.root_path.clone(),
            }
        });
        browser.content_scroll = 0;
        browser.task_scroll = 0;
        browser.step_tree_scroll = 0;
        browser.step_content_scroll = 0;
    }
}

/// 把主 repo 与子 repo Workflow 展平为可选目标序列。
///
/// 适用场景：键盘上下移动选择。示例：root -> project -> task 依次排列。
pub(super) fn workflow_targets(tree: &WorkflowTree) -> Vec<WorkflowSelectionTarget> {
    let mut targets = Vec::new();
    for current in workflow_trees_for_display(tree) {
        targets.push(WorkflowSelectionTarget::WorkspaceRoot {
            root_path: current.root_path.clone(),
        });
        for project in workflow_projects_for_display(current) {
            targets.push(WorkflowSelectionTarget::Project {
                root_path: project.root_path.clone(),
            });
            // task 紧跟所属 project，保持与列视图一致的顺序。
            targets.extend(workflow_tasks_for_display(project).into_iter().map(|task| {
                WorkflowSelectionTarget::Task {
                    task_path: task.path.clone(),
                }
            }));
        }
    }
    targets
}

/// 查找当前选择对应的 step。
///
/// 适用场景：右下角只渲染选中 step 自己的 Markdown。示例：[1,0] -> 第二个父 step 的首个子 step。
fn selected_step<'a>(
    task: &'a WorkflowTaskNode,
    selected: Option<&WorkflowSelectionTarget>,
) -> Option<&'a WorkflowStepNode> {
    let WorkflowSelectionTarget::Step {
        task_path,
        step_path,
    } = selected?
    else {
        return None;
    };
    if task_path != &task.path {
        return None;
    }
    workflow_step_node_at_path(&task.steps, step_path)
}

/// 返回当前选择对应的完整 Markdown 文档。
///
/// 适用场景：root、project 和 task 使用同一个只读预览。示例：task -> 原始 task Markdown。
pub(super) fn selected_markdown<'a>(
    tree: &'a WorkflowTree,
    selected: Option<&WorkflowSelectionTarget>,
) -> Option<Cow<'a, str>> {
    let selected = selected?;
    for current in workflow_trees(tree) {
        match selected {
            WorkflowSelectionTarget::WorkspaceRoot { root_path }
                if &current.root_path == root_path =>
            {
                return Some(Cow::Borrowed(&current.content));
            }
            WorkflowSelectionTarget::Project { root_path } => {
                if let Some(project) = current
                    .projects
                    .iter()
                    .find(|project| &project.root_path == root_path)
                {
                    return Some(Cow::Borrowed(&project.content));
                }
            }
            WorkflowSelectionTarget::Task { task_path }
            | WorkflowSelectionTarget::Step { task_path, .. } => {
                if let Some(task) = current
                    .projects
                    .iter()
                    .flat_map(|project| &project.tasks)
                    .find(|task| &task.path == task_path)
                {
                    return match selected {
                        WorkflowSelectionTarget::Task { .. } => {
                            Some(Cow::Borrowed(task.desc.as_str()))
                        }
                        WorkflowSelectionTarget::Step { .. } => selected_step(task, Some(selected))
                            .map(|step| Cow::Borrowed(step.desc.as_str())),
                        WorkflowSelectionTarget::WorkspaceRoot { .. }
                        | WorkflowSelectionTarget::Project { .. } => None,
                    };
                }
            }
            WorkflowSelectionTarget::WorkspaceRoot { .. } => {}
        }
    }
    None
}
