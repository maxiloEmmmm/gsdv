//! TUI 只读 Workflow 浏览器与轻量 Markdown 渲染。

use super::*;
use crate::workspace::workflow::workflow_selected_markdown;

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
    /// Vertical position of the Repo, Project, Task and Step columns.
    pub column_scrolls: [column_scroll::ColumnScroll; 4],
}

impl WorkflowBrowser {
    /// The wheel over one of the four columns moves its rows; false elsewhere. Example: 40 steps on
    /// 30 rows, down over them -> three further.
    pub(super) fn wheel(&mut self, event: &MouseEvent, size: (u16, u16)) -> bool {
        let down = match event.kind {
            MouseEventKind::ScrollUp => false,
            MouseEventKind::ScrollDown => true,
            _ => return false,
        };
        let columns = workflow_workbench_rect(size).x;
        if event.column >= columns || event.row >= size.1.saturating_sub(1) {
            return false;
        }
        let at = usize::from(event.column / (columns / 4));
        self.column_scrolls[at.min(3)].wheel(down);
        true
    }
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
    let selection_exists = workflow_selected_markdown(tree, browser.selected.as_ref()).is_some();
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
