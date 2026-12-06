use crate::workflow::{WorkflowProjectNode, WorkflowTaskNode, WorkflowTree};
use std::path::Path;
/// 返回 workflow root 的可复制路径。
///
/// 适用场景：子 repo root 复制时保留 workspace 相对 repo 前缀。
/// 例：`services/api -> services/api > root.md`。
pub fn workflow_root_copy_path(tree: &WorkflowTree) -> String {
    let mut parts = workflow_repo_copy_parts(&tree.repo_path);
    parts.push("root.md".to_string());
    workflow_path_from_parts(&parts)
}

/// 返回 workflow project 的可复制路径。
///
/// 适用场景：主 repo 保持旧格式，子 repo 增加 repo 相对路径。
/// 例：`services/api + main -> services/api > main`。
pub fn workflow_project_copy_path(tree: &WorkflowTree, project: &WorkflowProjectNode) -> String {
    let mut parts = workflow_repo_copy_parts(&tree.repo_path);
    parts.push(project.label.clone());
    workflow_path_from_parts(&parts)
}

/// 返回 workflow task 的可复制路径。
///
/// 适用场景：右键复制 task 逻辑路径。
/// 例：`services/api + main + build -> services/api > main > build`。
pub fn workflow_task_copy_path(
    tree: &WorkflowTree,
    project: &WorkflowProjectNode,
    task: &WorkflowTaskNode,
) -> String {
    let mut parts = workflow_repo_copy_parts(&tree.repo_path);
    parts.push(project.label.clone());
    parts.push(task.label.clone());
    workflow_path_from_parts(&parts)
}

/// 返回 repo 相对路径对应的复制前缀。
///
/// 适用场景：主 repo 不加前缀，子 repo 将完整相对路径作为一个层级。
/// 例：`services/api -> ["services/api"]`。
pub fn workflow_repo_copy_parts(repo_path: &Path) -> Vec<String> {
    (!repo_path.as_os_str().is_empty())
        .then(|| repo_path.to_string_lossy().into_owned())
        .into_iter()
        .collect()
}

/// 将 workflow 层级拼成右键复制用的路径。
pub fn workflow_path_from_parts(parts: &[String]) -> String {
    parts.join(" > ")
}
