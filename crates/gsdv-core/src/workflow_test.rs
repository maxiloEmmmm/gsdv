use super::workflow::{
    SpecRead, WorkflowMutationRequest, WorkflowSaveRequest, WorkflowTree, apply_workflow_mutation,
    load_workspace_workflow, save_workflow_step_editor, workflow_step_editor_from_node,
    workflow_task_editor_from_node,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 加载单仓库 workspace 的 workflow tree（先惰性迁移旧结构），测试专用。
///
/// 例：`/w`（`gsdv-spec/a1b2.root.md`）-> id `a1b2` 的树。
pub(crate) fn load_workflow_tree(workspace_root: &Path) -> Result<WorkflowTree, String> {
    let read = SpecRead {
        rel: PathBuf::new(),
        root: workspace_root.to_path_buf(),
        migrate: true,
    };
    load_workspace_workflow(workspace_root, &[read]).map(|(tree, _)| tree)
}

/// 验证 workflow task 会按二级 checkbox heading 解析扁平 step。
#[test]
fn workflow_task_parses_heading_steps() {
    let root = workflow_fixture("workflow-heading-steps");

    let tree = load_workflow_tree(&root).unwrap();

    let task = &tree.projects[0].tasks[0];
    assert_eq!(task.label, "a");
    assert_eq!(task.desc, "Task intro\n");
    assert_eq!(task.steps.len(), 2);
    assert_eq!(task.steps[0].path, vec![0]);
    assert_eq!(task.steps[0].title, "完成中文 step");
    assert!(task.steps[0].checked);
    assert_eq!(task.steps[0].desc, "doc desc\nstep desc");
    assert!(task.steps[0].children.is_empty());
    assert_eq!(task.steps[1].title, "next step with spaces");
    assert!(!task.steps[1].checked);

    let editor = workflow_step_editor_from_node(&task.path, &task.steps[0]);
    assert_eq!(editor.step_text, "doc desc\nstep desc");
    assert!(!editor.is_dirty());
    let task_editor = workflow_task_editor_from_node(task);
    assert_eq!(task_editor.task_text, "Task intro\n");
    assert!(!task_editor.is_dirty());

    let _ = fs::remove_dir_all(root);
}

/// 验证保存 workflow task 说明只写回首个 step 之前的内容。
#[test]
fn workflow_save_updates_task_desc() {
    let root = workflow_fixture("workflow-save-task-desc");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    save_workflow_step_editor(
        &root,
        WorkflowSaveRequest {
            task_path: task_path.clone(),
            task_text: "Updated task intro\n".to_string(),
            step_path: None,
            step_text: None,
        },
    )
    .unwrap();

    let content = fs::read_to_string(root.join(task_path)).unwrap();
    assert!(content.starts_with("Updated task intro\n\n## [x]aaaaaa 完成中文 step\n"));
    assert!(content.contains("doc desc\nstep desc\n"));

    let _ = fs::remove_dir_all(root);
}

/// 验证保存 workflow step 只写回当前 heading 下的正文。
#[test]
fn workflow_save_updates_step_desc() {
    let root = workflow_fixture("workflow-save");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    save_workflow_step_editor(
        &root,
        WorkflowSaveRequest {
            task_path: task_path.clone(),
            task_text: "Task intro\n".to_string(),
            step_path: Some(vec![0]),
            step_text: Some("next desc\nmore".to_string()),
        },
    )
    .unwrap();

    let content = fs::read_to_string(root.join(task_path)).unwrap();
    assert!(content.contains("## [x]aaaaaa 完成中文 step\nnext desc\nmore\n"));
    assert!(content.contains("## [ ]bbbbbb next step with spaces\npending desc\n"));

    let _ = fs::remove_dir_all(root);
}

/// 验证 task 说明不能保存新的 step heading。
#[test]
fn workflow_save_rejects_step_heading_inside_task_desc() {
    let root = workflow_fixture("workflow-save-heading-task-desc");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    let error = save_workflow_step_editor(
        &root,
        WorkflowSaveRequest {
            task_path,
            task_text: "before\n## [ ] nested\n".to_string(),
            step_path: None,
            step_text: None,
        },
    )
    .unwrap_err();

    assert!(error.contains("level-2 checkbox headings"));

    let _ = fs::remove_dir_all(root);
}

/// 验证 step 正文不能保存新的 step heading。
#[test]
fn workflow_save_rejects_step_heading_inside_desc() {
    let root = workflow_fixture("workflow-save-heading-desc");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    let error = save_workflow_step_editor(
        &root,
        WorkflowSaveRequest {
            task_path,
            task_text: "Task intro\n".to_string(),
            step_path: Some(vec![0]),
            step_text: Some("before\n## [ ] nested\n".to_string()),
        },
    )
    .unwrap_err();

    assert!(error.contains("level-2 checkbox headings"));

    let _ = fs::remove_dir_all(root);
}

/// 验证新增 workflow task 会创建空 Markdown 文件。
#[test]
fn workflow_add_task_creates_empty_file() {
    let root = workflow_fixture("workflow-add-task");

    apply_workflow_mutation(
        &root,
        WorkflowMutationRequest::AddTask {
            spec_path: PathBuf::from("gsdv-spec"),
            project_key: "pr01.project1".to_string(),
            task_key: "new.task".to_string(),
        },
    )
    .unwrap();

    let created = fs::read_dir(root.join("gsdv-spec/ps/pr01.project1"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".task-new.task.md"))
        })
        .expect("created task file");
    assert_eq!(fs::read_to_string(created).unwrap(), "");

    let _ = fs::remove_dir_all(root);
}

/// 验证新增 step 会追加二级 checkbox heading 和正文。
#[test]
fn workflow_add_step_appends_heading() {
    let root = workflow_fixture("workflow-add-step");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    apply_workflow_mutation(
        &root,
        WorkflowMutationRequest::AddStep {
            task_path: task_path.clone(),
            key: "新增 step title".to_string(),
            desc: "new desc".to_string(),
        },
    )
    .unwrap();

    let content = fs::read_to_string(root.join(task_path)).unwrap();
    let heading = content.lines().rev().nth(1).expect("appended step heading");
    assert!(heading.starts_with("## [ ]") && heading.ends_with(" 新增 step title"));
    assert!(content.ends_with("\nnew desc\n"));

    let _ = fs::remove_dir_all(root);
}

/// 验证新增 step 不允许同 task 内标题重复。
#[test]
fn workflow_add_step_rejects_duplicate_title() {
    let root = workflow_fixture("workflow-add-duplicate");

    let error = apply_workflow_mutation(
        &root,
        WorkflowMutationRequest::AddStep {
            task_path: PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md"),
            key: "完成中文 step".to_string(),
            desc: String::new(),
        },
    )
    .unwrap_err();

    assert!(error.contains("already exists"));

    let _ = fs::remove_dir_all(root);
}

/// 验证 step 标题可以包含空格和中文。
#[test]
fn workflow_rename_step_allows_spaces_and_chinese() {
    let root = workflow_fixture("workflow-rename-step");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    apply_workflow_mutation(
        &root,
        WorkflowMutationRequest::RenameStep {
            task_path: task_path.clone(),
            step_path: vec![1],
            new_key: "新的 step 名称".to_string(),
        },
    )
    .unwrap();

    let content = fs::read_to_string(root.join(task_path)).unwrap();
    assert!(content.contains("## [ ]bbbbbb 新的 step 名称\npending desc\n"));
    assert!(!content.contains("## [ ]bbbbbb next step with spaces"));

    let _ = fs::remove_dir_all(root);
}

/// 验证删除 step 会删除整个二级 heading 区块。
#[test]
fn workflow_delete_step_removes_heading_block() {
    let root = workflow_fixture("workflow-delete-step");
    let task_path = PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md");

    apply_workflow_mutation(
        &root,
        WorkflowMutationRequest::DeleteStep {
            task_path: task_path.clone(),
            step_path: vec![0],
        },
    )
    .unwrap();

    let content = fs::read_to_string(root.join(task_path)).unwrap();
    assert!(!content.contains("完成中文 step"));
    assert!(!content.contains("doc desc"));
    assert!(content.contains("## [ ]bbbbbb next step with spaces\npending desc\n"));

    let _ = fs::remove_dir_all(root);
}

/// 验证 task/project key 仍不允许空白字符。
#[test]
fn workflow_rename_task_rejects_whitespace_key() {
    let root = workflow_fixture("workflow-rename-whitespace");

    let error = apply_workflow_mutation(
        &root,
        WorkflowMutationRequest::RenameTask {
            task_path: PathBuf::from("gsdv-spec/ps/pr01.project1/ta01.task-a.md"),
            new_key: "bad key".to_string(),
        },
    )
    .unwrap_err();

    assert!(error.contains("spaces or newlines"));

    let _ = fs::remove_dir_all(root);
}

/// 创建带有 gsdv-spec 的临时 workspace。
fn workflow_fixture(name: &str) -> PathBuf {
    let root = unique_temp_dir(name);
    let project = root.join("gsdv-spec/ps/pr01.project1");
    fs::create_dir_all(&project).unwrap();
    fs::write(root.join("gsdv-spec/rt01.root.md"), "# root\n").unwrap();
    fs::write(project.join("root.md"), "# project1\n").unwrap();
    fs::write(
        project.join("ta01.task-a.md"),
        "Task intro\n\n## [x]aaaaaa 完成中文 step\ndoc desc\nstep desc\n\n## [ ]bbbbbb next step with spaces\npending desc\n",
    )
    .unwrap();
    root
}

/// 生成不会和并发测试互相覆盖的临时目录。
fn unique_temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("gsdv-{name}-{nanos}"))
}

/// 构造一个 step 节点，测试专用。
///
/// 例：`step("a1", &[0], "a", Some(true), vec![])` -> 勾选的顶层 step。
fn step(
    id: &str,
    path: &[usize],
    title: &str,
    checked: Option<bool>,
    children: Vec<super::workflow::WorkflowStepNode>,
) -> super::workflow::WorkflowStepNode {
    super::workflow::WorkflowStepNode {
        id: id.to_string(),
        path: path.to_vec(),
        title: title.to_string(),
        checked: checked.unwrap_or(false),
        checkable: checked.is_some(),
        desc: String::new(),
        children,
    }
}

/// 构造一棵只有一个 project、一个 task 的仓库树，测试专用。
///
/// 例：`repo_tree("", "rt01", steps)` -> 主仓库；`repo_tree("services/api", ..)` -> 子仓库。
fn repo_tree(
    repo_path: &str,
    id: &str,
    steps: Vec<super::workflow::WorkflowStepNode>,
) -> WorkflowTree {
    let spec = PathBuf::from(repo_path).join("gsdv-spec");
    let project_dir = spec.join("ps/pr01.project1");
    WorkflowTree {
        id: id.to_string(),
        repo_path: PathBuf::from(repo_path),
        spec_path: spec.clone(),
        root_path: spec.join(format!("{id}.root.md")),
        projects: vec![super::workflow::WorkflowProjectNode {
            id: "pr01".to_string(),
            key: "pr01.project1".to_string(),
            label: "project1".to_string(),
            root_path: project_dir.join("root.md"),
            content: String::new(),
            docs: Vec::new(),
            tasks: vec![super::workflow::WorkflowTaskNode {
                id: "ta01".to_string(),
                label: "a".to_string(),
                path: project_dir.join("ta01.task-a.md"),
                desc: String::new(),
                steps,
                references: String::new(),
            }],
        }],
        ..WorkflowTree::default()
    }
}

/// 主仓库：父 step（勾选）下两个子 step（一勾一未勾）+ 一个无 checkbox 的标题 step；外加子仓库。
///
/// 例：主仓库进度 `2/3`；子仓库 `services/api` 一个未勾 step。
fn nested_tree() -> WorkflowTree {
    let mut root = repo_tree(
        "",
        "rt01",
        vec![
            step(
                "aaaaaa",
                &[0],
                "parent",
                Some(true),
                vec![
                    step("c77e01", &[0, 0], "a", Some(true), vec![]),
                    step("c77e02", &[0, 1], "b", Some(false), vec![]),
                ],
            ),
            step("dddddd", &[1], "heading", None, vec![]),
        ],
    );
    root.sub_workflows = vec![repo_tree(
        "services/api",
        "sv01",
        vec![step("eeeeee", &[0], "sub", Some(false), vec![])],
    )];
    root
}

/// Step 目标，测试专用。例：`step_target(&tree, &[0, 1])`。
fn step_target(
    tree: &WorkflowTree,
    step_path: &[usize],
) -> super::workflow::WorkflowSelectionTarget {
    super::workflow::WorkflowSelectionTarget::Step {
        task_path: tree.projects[0].tasks[0].path.clone(),
        step_path: step_path.to_vec(),
    }
}

/// 复制路径：工作区相对文件路径；Step 用稳定 ID 作锚点；子仓库保留仓库前缀。
#[test]
fn workflow_copy_path_is_workspace_relative_with_step_id() {
    use super::workflow::{WorkflowSelectionTarget, workflow_copy_path};
    let tree = nested_tree();
    assert_eq!(
        workflow_copy_path(&tree, &step_target(&tree, &[0, 1])).as_deref(),
        Some("gsdv-spec/ps/pr01.project1/ta01.task-a.md#c77e02")
    );
    let root = WorkflowSelectionTarget::WorkspaceRoot {
        root_path: tree.root_path.clone(),
    };
    assert_eq!(
        workflow_copy_path(&tree, &root).as_deref(),
        Some("gsdv-spec/rt01.root.md")
    );
    let sub = &tree.sub_workflows[0];
    let project = WorkflowSelectionTarget::Project {
        root_path: sub.projects[0].root_path.clone(),
    };
    assert_eq!(
        workflow_copy_path(&tree, &project).as_deref(),
        Some("services/api/gsdv-spec/ps/pr01.project1/root.md")
    );
    assert_eq!(
        workflow_copy_path(&tree, &step_target(sub, &[0])).as_deref(),
        Some("services/api/gsdv-spec/ps/pr01.project1/ta01.task-a.md#eeeeee")
    );
    // 不存在的 step 不产生路径。
    assert_eq!(workflow_copy_path(&tree, &step_target(&tree, &[9])), None);
}

/// Windows 风格的分隔符在复制结果里统一成 `/`。
#[test]
fn workflow_copy_path_normalizes_backslashes() {
    use super::workflow::{WorkflowSelectionTarget, workflow_copy_path};
    let mut tree = nested_tree();
    let task_path = PathBuf::from("services\\api\\gsdv-spec\\ps\\p\\ta01.task-a.md");
    tree.projects[0].tasks[0].path = task_path.clone();
    let task = WorkflowSelectionTarget::Task { task_path };
    assert_eq!(
        workflow_copy_path(&tree, &task).as_deref(),
        Some("services/api/gsdv-spec/ps/p/ta01.task-a.md")
    );
}

/// 合并标题取第一个所选 step 的标题，嵌套 step 也能找到。
#[test]
fn workflow_merge_default_title_finds_nested_step() {
    use super::workflow::workflow_merge_default_title;
    let tree = nested_tree();
    let task = &tree.projects[0].tasks[0];
    assert_eq!(
        workflow_merge_default_title(task, &[vec![0, 1], vec![0, 0]]),
        "b"
    );
    assert_eq!(
        workflow_merge_default_title(task, &[vec![7]]),
        "merged-step"
    );
}

/// 进度递归统计嵌套 step，标题 step 不计入；Repo 进度不含子仓库。
#[test]
fn workflow_progress_counts_nested_checkboxes() {
    let tree = nested_tree();
    let task = &tree.projects[0].tasks[0];
    assert_eq!((task.progress().done, task.progress().total), (2, 3));
    assert!(!task.progress().complete());
    assert_eq!(tree.progress(), tree.projects[0].progress());
    assert_eq!(tree.progress().total, 3);
    assert!((task.progress().ratio() - 2.0 / 3.0).abs() < f32::EPSILON);
    let mut done = nested_tree();
    done.projects[0].tasks[0].steps[0].children[1].checked = true;
    assert!(done.projects[0].tasks[0].progress().complete());
}

/// 选中 Step 时，所属仓库、project、task 都能被定位到；子仓库目标定位到子仓库树。
#[test]
fn workflow_selected_task_follows_step() {
    use super::workflow::{
        workflow_selected_project, workflow_selected_task, workflow_selected_tree,
    };
    let tree = nested_tree();
    let sub = &tree.sub_workflows[0];
    let target = step_target(sub, &[0]);
    let owner = workflow_selected_tree(&tree, Some(&target)).unwrap();
    assert_eq!(owner.repo_path, PathBuf::from("services/api"));
    assert_eq!(
        workflow_selected_project(owner, Some(&target)).map(|p| &p.root_path),
        Some(&sub.projects[0].root_path)
    );
    assert_eq!(
        workflow_selected_task(owner, Some(&target)).map(|t| &t.path),
        Some(&sub.projects[0].tasks[0].path)
    );
    assert!(workflow_selected_tree(&tree, None).is_none());
}

/// Step 的 Busy Agent 冒泡到 Task、Project、Repo，但不影响兄弟 Step 和其它仓库。
#[test]
fn workflow_busy_bubbles_to_ancestors() {
    use super::workflow::{WorkflowSelectionTarget, workflow_selection_is_busy};
    use crate::data::{WorkflowAgentTarget, WorkflowAgentTargetKind};
    let tree = nested_tree();
    let busy = [WorkflowAgentTarget {
        kind: WorkflowAgentTargetKind::Step,
        repo_path: PathBuf::new(),
        repo_id: "rt01".to_string(),
        project_id: Some("pr01".to_string()),
        task_id: Some("ta01".to_string()),
        step_id: Some("c77e02".to_string()),
    }];
    let task = WorkflowSelectionTarget::Task {
        task_path: tree.projects[0].tasks[0].path.clone(),
    };
    let project = WorkflowSelectionTarget::Project {
        root_path: tree.projects[0].root_path.clone(),
    };
    let repo = WorkflowSelectionTarget::WorkspaceRoot {
        root_path: tree.root_path.clone(),
    };
    for target in [&step_target(&tree, &[0, 1]), &task, &project, &repo] {
        assert!(
            workflow_selection_is_busy(&tree, target, &busy),
            "{target:?}"
        );
    }
    assert!(!workflow_selection_is_busy(
        &tree,
        &step_target(&tree, &[0, 0]),
        &busy
    ));
    let sub_repo = WorkflowSelectionTarget::WorkspaceRoot {
        root_path: tree.sub_workflows[0].root_path.clone(),
    };
    assert!(!workflow_selection_is_busy(&tree, &sub_repo, &busy));
}
