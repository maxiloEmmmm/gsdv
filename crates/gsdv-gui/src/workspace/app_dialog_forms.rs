//! 弹窗的公共骨架：确认框头部与按钮行、工作流 key 表单、Agent 工作目录表单。
//!
//! `app_dialogs` 的各个分支只描述文案和命令，绘制流程在这里只写一份。

use super::*;
use egui_antd::{TextKind, typography};

/// 按钮行里的一个按钮。
pub(super) struct DialogButton<'a> {
    /// 按钮文案（已翻译）。
    label: &'a str,
    /// 是否用主按钮样式。
    primary: bool,
    /// 点击后派发的命令；`None` 表示只关闭弹窗（取消）。
    command: Option<DialogCommand>,
}

impl<'a> DialogButton<'a> {
    /// 主按钮。示例：`primary("Delete", Some(cmd))` -> 主样式，点击派发 `cmd` 并关闭。
    pub(super) fn primary(label: &'a str, command: Option<DialogCommand>) -> Self {
        Self {
            label,
            primary: true,
            command,
        }
    }

    /// 次按钮。示例：`secondary("Cancel", None)` -> 点击只关闭弹窗。
    pub(super) fn secondary(label: &'a str, command: Option<DialogCommand>) -> Self {
        Self {
            label,
            primary: false,
            command,
        }
    }
}

/// 确认框头部：警告图标、粗体标题、若干次要说明行。
///
/// 示例：`("Delete folder?", ["docs/a"])` -> 图标右侧两行文字。
pub(super) fn confirm_header(ui: &mut Ui, icon_color: Color32, title: &str, details: &[&str]) {
    ui.horizontal(|ui| {
        egui_antd::icon(ui, egui_antd::Icon::Warning, 24.0, icon_color);
        ui.vertical(|ui| {
            typography(ui, TextKind::Strong, title);
            for detail in details {
                typography(ui, TextKind::Secondary, detail);
            }
        });
    });
}

/// 右对齐的按钮行，第一个按钮在最右边；每个按钮点击后都关闭弹窗。
///
/// 返回 `Some(command)` 表示点了按钮（`command` 为 `None` 即取消），`None` 表示没点。
/// 示例：`[Delete(cmd), Cancel]`，点 Cancel -> `Some(None)`。
pub(super) fn dialog_buttons(
    ui: &mut Ui,
    buttons: Vec<DialogButton<'_>>,
) -> Option<Option<DialogCommand>> {
    let mut clicked = None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        for button in buttons {
            let response = if button.primary {
                primary_action(ui, button.label)
            } else {
                secondary_action(ui, button.label)
            };
            if response.clicked() {
                clicked = Some(button.command);
            }
        }
    });
    clicked
}

/// 工作流未保存切换确认（主弹窗层与 Quick 层共用）。
///
/// 示例：点 Save -> `Some(Some(SaveWorkflowThenSelect(target, mode)))`；点 Cancel -> `Some(None)`。
pub(super) fn workflow_unsaved_switch_body(
    ui: &mut Ui,
    language: AppLanguage,
    target: &WorkflowSelectionTarget,
    open_mode: WorkflowTargetOpenMode,
) -> Option<Option<DialogCommand>> {
    confirm_header(
        ui,
        theme::warning(),
        i18n::text(language, "You have unsaved workflow changes"),
        &[i18n::text(
            language,
            "Save both panes before switching, discard edits, or stay here.",
        )],
    );
    ui.add_space(18.0);
    dialog_buttons(
        ui,
        vec![
            DialogButton::secondary(i18n::text(language, "Cancel"), None),
            DialogButton::secondary(
                i18n::text(language, "Discard"),
                Some(DialogCommand::DiscardWorkflowThenSelect(
                    target.clone(),
                    open_mode,
                )),
            ),
            DialogButton::primary(
                i18n::text(language, "Save"),
                Some(DialogCommand::SaveWorkflowThenSelect(
                    target.clone(),
                    open_mode,
                )),
            ),
        ],
    )
}

/// 离开未保存的 NMK 文档时的询问（换文档与退出共用），`titles` 是列出的文档。
///
/// 示例：点 Save -> `Some(Some(leave(true)))`；点 Cancel -> `Some(None)`；没点 -> `None`。
pub(super) fn nmk_unsaved_body(
    ui: &mut Ui,
    language: AppLanguage,
    titles: &[String],
    leave: impl Fn(bool) -> DialogCommand,
) -> Option<Option<DialogCommand>> {
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let unsaved = i18n::text(language, "You have unsaved changes");
    confirm_header(ui, theme::warning(), unsaved, &titles);
    ui.add_space(18.0);
    dialog_buttons(
        ui,
        vec![
            DialogButton::secondary(i18n::text(language, "Cancel"), None),
            DialogButton::secondary(i18n::text(language, "Discard"), Some(leave(false))),
            DialogButton::primary(i18n::text(language, "Save"), Some(leave(true))),
        ],
    )
}

/// 一个工作流 key 表单（新建 / 重命名 / 合并）的文案和可编辑草稿。
struct WorkflowForm<'a> {
    /// 粗体标题。
    title: &'static str,
    /// 标题下的上下文行：标签与值（新建项目没有）。
    context: Option<(&'static str, String)>,
    /// 输入框上方的标签。
    field: &'static str,
    /// 输入框占位文字。
    placeholder: &'static str,
    /// 确认按钮文案。
    confirm: &'static str,
    /// 输入框编辑的 key（或标题）。
    key: &'a mut String,
    /// 新建步骤的说明（其余表单没有）。
    desc: Option<&'a mut String>,
}

/// 取出工作流表单弹窗的文案与草稿；不是工作流表单时返回 `None`。
///
/// 示例：`WorkflowRenameTask { task_path: "ps/a/t.md", .. }` -> 标题 "Rename workflow task"、上下文 TASK。
fn workflow_form(dialog: &mut AppDialog) -> Option<WorkflowForm<'_>> {
    let form = match dialog {
        AppDialog::WorkflowAddProject { key, .. } => WorkflowForm {
            title: "New workflow project",
            context: None,
            field: "KEY",
            placeholder: "project-key",
            confirm: "Create",
            key,
            desc: None,
        },
        AppDialog::WorkflowAddTask {
            project_key, key, ..
        } => WorkflowForm {
            title: "New workflow task",
            context: Some(("PROJECT", project_key.clone())),
            field: "KEY",
            placeholder: "task-key",
            confirm: "Create",
            key,
            desc: None,
        },
        AppDialog::WorkflowAddStep {
            task_path,
            key,
            desc,
        } => WorkflowForm {
            title: "New workflow step",
            context: Some(("TASK", display_path(task_path))),
            field: "TITLE",
            placeholder: "Step title",
            confirm: "Create",
            key,
            desc: Some(desc),
        },
        AppDialog::WorkflowRenameProject { project_path, key } => WorkflowForm {
            title: "Rename workflow project",
            context: Some(("CURRENT", display_path(project_path))),
            field: "KEY",
            placeholder: "project-key",
            confirm: "Save",
            key,
            desc: None,
        },
        AppDialog::WorkflowRenameTask { task_path, key } => WorkflowForm {
            title: "Rename workflow task",
            context: Some(("TASK", display_path(task_path))),
            field: "KEY",
            placeholder: "task-key",
            confirm: "Save",
            key,
            desc: None,
        },
        AppDialog::WorkflowRenameStep { task_path, key, .. } => WorkflowForm {
            title: "Rename workflow step",
            context: Some(("TASK", display_path(task_path))),
            field: "KEY",
            placeholder: "step.key",
            confirm: "Save",
            key,
            desc: None,
        },
        AppDialog::WorkflowMergeSteps {
            task_path, title, ..
        } => WorkflowForm {
            title: "Merge workflow steps",
            context: Some(("TASK", display_path(task_path))),
            field: "TITLE",
            placeholder: "Merged step title",
            confirm: "Merge",
            key: title,
            desc: None,
        },
        _ => return None,
    };
    Some(form)
}

/// 由工作流表单的当前草稿生成文件修改请求；不是工作流表单时返回 `None`。
///
/// 示例：`WorkflowAddProject { spec_path, key: "api" }` -> `AddProject { project_key: "api" }`。
fn workflow_form_request(dialog: &AppDialog) -> Option<WorkflowMutationRequest> {
    let request = match dialog.clone() {
        AppDialog::WorkflowAddProject { spec_path, key } => WorkflowMutationRequest::AddProject {
            spec_path,
            project_key: key,
        },
        AppDialog::WorkflowAddTask {
            spec_path,
            project_key,
            key,
        } => WorkflowMutationRequest::AddTask {
            spec_path,
            project_key,
            task_key: key,
        },
        AppDialog::WorkflowAddStep {
            task_path,
            key,
            desc,
        } => WorkflowMutationRequest::AddStep {
            task_path,
            key,
            desc,
        },
        AppDialog::WorkflowRenameProject { project_path, key } => {
            WorkflowMutationRequest::RenameProject {
                project_path,
                new_key: key,
            }
        }
        AppDialog::WorkflowRenameTask { task_path, key } => WorkflowMutationRequest::RenameTask {
            task_path,
            new_key: key,
        },
        AppDialog::WorkflowRenameStep {
            task_path,
            step_path,
            key,
        } => WorkflowMutationRequest::RenameStep {
            task_path,
            step_path,
            new_key: key,
        },
        AppDialog::WorkflowMergeSteps {
            task_path,
            step_paths,
            title,
        } => WorkflowMutationRequest::MergeSteps {
            task_path,
            step_paths,
            title,
        },
        _ => return None,
    };
    Some(request)
}

/// 绘制工作流 key 表单，草稿直接写回 `dialog`；`key_error` 校验当前请求。
///
/// 返回 `Some(Some(request))` 提交、`Some(None)` 取消、`None` 继续编辑（不是工作流表单时也是 `None`）。
/// 示例：New project 输入 `api` 后回车 -> `Some(Some(AddProject { project_key: "api" }))`。
pub(super) fn workflow_form_body(
    ui: &mut Ui,
    language: AppLanguage,
    dialog: &mut AppDialog,
    key_error: impl FnOnce(&WorkflowMutationRequest) -> Option<String>,
) -> Option<Option<WorkflowMutationRequest>> {
    let form = workflow_form(dialog)?;
    let confirm = form.confirm;
    typography(ui, TextKind::Strong, i18n::text(language, form.title));
    ui.add_space(12.0);
    if let Some((label, value)) = &form.context {
        typography(ui, TextKind::Secondary, i18n::text(language, label));
        typography(ui, TextKind::Body, value);
        ui.add_space(10.0);
    }
    typography(ui, TextKind::Secondary, i18n::text(language, form.field));
    let response = ui.add(
        egui_antd::Input::new(form.key)
            .placeholder(form.placeholder)
            .width(f32::INFINITY),
    );
    keep_focus(&response);
    if let Some(desc) = form.desc {
        ui.add_space(10.0);
        typography(ui, TextKind::Secondary, i18n::text(language, "DESC"));
        ui.add(
            egui_antd::Input::new(desc)
                .multiline(6)
                .textarea_height(140.0)
                .width(f32::INFINITY),
        );
    }
    let request = workflow_form_request(dialog)?;
    let error = key_error(&request);
    if let Some(error) = error.as_ref() {
        ui.add_space(6.0);
        typography(ui, TextKind::Warning, error);
    }
    ui.add_space(12.0);
    let can_submit = error.is_none();
    let enter_submit =
        can_submit && response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let mut outcome = None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if secondary_action(ui, i18n::text(language, "Cancel")).clicked() {
            outcome = Some(None);
        }
        if ui
            .add_enabled(
                can_submit,
                egui_antd::Button::primary(i18n::text(language, confirm)),
            )
            .clicked()
            || enter_submit
        {
            outcome = Some(Some(request));
        }
    });
    outcome
}

/// Agent 工作目录表单的两种用途。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkDirKind {
    /// Agent 进程的工作目录。
    Agent,
    /// Code（Helix）额外查找路径。
    Helix,
}

/// 绘制 Agent / Code 工作目录表单，草稿直接写回 `work_dir`。
///
/// `agent` 为 `None`（Agent 已不在）时只少一行说明；返回值同 [`dialog_buttons`]：
/// `Some(true)` 保存、`Some(false)` 取消、`None` 继续编辑。
/// 示例：点 Choose... 选中 `/repo/sub` -> 草稿变成 `/repo/sub`，返回 `None`。
pub(super) fn work_dir_form_body(
    ui: &mut Ui,
    language: AppLanguage,
    kind: WorkDirKind,
    agent: Option<&gsdv_core::terminal_launch::TerminalWorkspaceMetadata>,
    work_dir: &mut String,
) -> Option<bool> {
    let (title, label, placeholder, picker_title) = match kind {
        WorkDirKind::Agent => (
            i18n::text(language, "Agent work-dir"),
            "WORK-DIR (OPTIONAL)",
            "empty uses workspace root",
            "Agent work-dir",
        ),
        WorkDirKind::Helix => (
            i18n::text(language, "Code work-dir"),
            "CODE WORK-DIR (OPTIONAL)",
            "extra path lookup for Code",
            i18n::text(language, "Code work-dir"),
        ),
    };
    typography(ui, TextKind::Strong, title);
    if let Some(agent) = agent {
        typography(
            ui,
            TextKind::Secondary,
            format!("{} · {}", agent.agent_kind.title(), agent.name),
        );
    }
    ui.add_space(12.0);
    typography(ui, TextKind::Secondary, i18n::text(language, label));
    let response = ui
        .horizontal(|ui| {
            let response = ui.add(
                egui_antd::Input::new(work_dir)
                    .placeholder(i18n::text(language, placeholder))
                    .width((ui.available_width() - 96.0).max(160.0)),
            );
            if secondary_action(ui, i18n::text(language, "Choose...")).clicked() {
                let start_dir =
                    work_dir_dialog_start_dir(work_dir, agent.map(|agent| agent.path.as_path()));
                let mut picker = rfd::FileDialog::new().set_title(picker_title);
                if let Some(start_dir) = start_dir {
                    picker = picker.set_directory(start_dir);
                }
                if let Some(path) = picker.pick_folder() {
                    *work_dir = path.to_string_lossy().to_string();
                }
            }
            response
        })
        .inner;
    ui.add_space(14.0);
    let mut outcome = (response.has_focus()
        && ui.input(|input| input.key_pressed(egui::Key::Enter)))
    .then_some(true);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if primary_action(ui, i18n::text(language, "Save")).clicked() {
            outcome = Some(true);
        }
        if secondary_action(ui, i18n::text(language, "Cancel")).clicked() {
            outcome = Some(false);
        }
    });
    outcome
}

/// 选择工作目录对话框的起始目录：输入是已存在目录就用它，否则用工作区根目录。
///
/// 示例：`("src", Some("/repo"))` 且 `src` 不存在 -> `Some("/repo")`。
pub(super) fn work_dir_dialog_start_dir(
    input: &str,
    workspace_path: Option<&Path>,
) -> Option<PathBuf> {
    let input = input.trim();
    if !input.is_empty() {
        let path = PathBuf::from(input);
        if path.is_dir() {
            return Some(path);
        }
    }
    workspace_path.map(Path::to_path_buf)
}
