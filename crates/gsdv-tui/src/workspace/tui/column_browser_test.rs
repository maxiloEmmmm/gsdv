use super::*;
use crate::workspace::workflow::WorkflowProjectNode;

/// 一个 step 节点。例：`step("c77e01", 0, "First step")`。
fn step(id: &str, index: usize, title: &str) -> WorkflowStepNode {
    WorkflowStepNode {
        id: id.to_string(),
        path: vec![index],
        title: title.to_string(),
        checked: false,
        checkable: true,
        desc: String::new(),
        children: Vec::new(),
    }
}

/// 单仓库 tree：project `core`，task `alpha` 下两个 step。
///
/// 例：task 路径 `gsdv-spec/ps/p001.core/t001.task-alpha.md`。
fn tree() -> WorkflowTree {
    let project = PathBuf::from("gsdv-spec/ps/p001.core");
    WorkflowTree {
        id: "r001".to_string(),
        spec_path: PathBuf::from("gsdv-spec"),
        root_path: PathBuf::from("gsdv-spec/r001.root.md"),
        projects: vec![WorkflowProjectNode {
            id: "p001".to_string(),
            key: "p001.core".to_string(),
            label: "core".to_string(),
            root_path: project.join("root.md"),
            content: String::new(),
            docs: Vec::new(),
            tasks: vec![WorkflowTaskNode {
                id: "t001".to_string(),
                label: "alpha".to_string(),
                path: project.join("t001.task-alpha.md"),
                desc: String::new(),
                steps: vec![
                    step("c77e01", 0, "First step"),
                    step("c77e02", 1, "Second step"),
                ],
                references: String::new(),
            }],
        }],
        ..WorkflowTree::default()
    }
}

/// 列视图每一行右键菜单的复制路径来自 core：task 文件路径，Step 追加稳定 step ID。
#[test]
fn copy_menu_uses_core_workflow_copy_path() {
    let tree = tree();
    let task_path = tree.projects[0].tasks[0].path.clone();
    let state = WorkflowUiState {
        tree: Some(tree),
        ..WorkflowUiState::default()
    };
    let mut browser = WorkflowBrowser {
        selected: Some(WorkflowSelectionTarget::Step {
            task_path: task_path.clone(),
            step_path: vec![1],
        }),
        ..WorkflowBrowser::default()
    };
    let size = (160, 30);
    let mut frame = vec![RenderLine::default(); usize::from(size.1)];
    let mut hit_regions = Vec::new();
    draw_workflow_columns(
        AppLanguage::English,
        &mut browser,
        &mut MarkdownWorkbenches::default(),
        &mut frame,
        size,
        Some(&state),
        None,
        &mut hit_regions,
        &local_image::LocalImageStore::default(),
    );
    let copy_path = |target: &WorkflowSelectionTarget| {
        hit_regions.iter().find_map(|region| match &region.right {
            Some(HitAction::WorkflowMenu(context)) if &context.target == target => {
                Some(context.copy_path.clone())
            }
            _ => None,
        })
    };
    let step = WorkflowSelectionTarget::Step {
        task_path: task_path.clone(),
        step_path: vec![1],
    };
    assert_eq!(
        copy_path(&step).as_deref(),
        Some("gsdv-spec/ps/p001.core/t001.task-alpha.md#c77e02")
    );
    let task = WorkflowSelectionTarget::Task { task_path };
    assert_eq!(
        copy_path(&task).as_deref(),
        Some("gsdv-spec/ps/p001.core/t001.task-alpha.md")
    );
    let repo = WorkflowSelectionTarget::WorkspaceRoot {
        root_path: PathBuf::from("gsdv-spec/r001.root.md"),
    };
    assert_eq!(copy_path(&repo).as_deref(), Some("gsdv-spec/r001.root.md"));
}

/// A list longer than the page follows the selected Step, and the wheel moves the column under it.
#[test]
fn a_long_step_column_scrolls() {
    let mut tree = tree();
    let task = &mut tree.projects[0].tasks[0];
    let task_path = task.path.clone();
    task.steps = (0..40)
        .map(|at| step(&format!("c7{at:04}"), at, &format!("Part {at:02}")))
        .collect();
    let state = WorkflowUiState {
        tree: Some(tree),
        ..WorkflowUiState::default()
    };
    let target = |at: usize| WorkflowSelectionTarget::Step {
        task_path: task_path.clone(),
        step_path: vec![at],
    };
    let mut browser = WorkflowBrowser {
        selected: Some(target(39)),
        ..WorkflowBrowser::default()
    };
    let size = (160, 20);
    // Whether the row of Step `at` can be clicked after a draw.
    let shows = |browser: &mut WorkflowBrowser, at: usize| {
        let mut frame = vec![RenderLine::default(); usize::from(size.1)];
        let mut hit_regions = Vec::new();
        draw_workflow_columns(
            AppLanguage::English,
            browser,
            &mut MarkdownWorkbenches::default(),
            &mut frame,
            size,
            Some(&state),
            None,
            &mut hit_regions,
            &local_image::LocalImageStore::default(),
        );
        hit_regions.iter().any(|region| {
            matches!(&region.right, Some(HitAction::WorkflowMenu(context)) if context.target == target(at))
        })
    };
    assert!(shows(&mut browser, 39));
    assert!(!shows(&mut browser, 0));
    let steps = workflow_workbench_rect(size).x - 2;
    let mut wheel = |column| {
        browser.wheel(
            &MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column,
                row: 5,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
    };
    assert!(!wheel(steps + 10));
    for _ in 0..14 {
        assert!(wheel(steps));
    }
    assert!(shows(&mut browser, 0));
    assert!(!shows(&mut browser, 39));
}
