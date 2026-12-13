//! 原生终端入口。
//!
//! TUI 只负责输入、布局和 ANSI 差量绘制；workspace、Agent、PTY、Hook、
//! 番茄钟和持久化继续由 `WorkspaceApp` 与唯一 `AppEvent` 队列持有。

use super::*;
use crate::workspace::nmk_model::{NmkAgentAction, NmkDefaults, NmkWorkspaceModels};
use crate::workspace::terminal_host::{
    TerminalTuiFrame, TerminalTuiMouseKind, TerminalTuiOutputMatch, TerminalTuiOutputSource,
    TerminalTuiOutputState, TerminalTuiOutputWatch,
};
use anyhow::{Context, Result};
use crossterm::event::{
    Event as TerminalEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use crossterm::queue;
use crossterm::style::Print;
use std::collections::BTreeMap;
use std::io::Stdout;
use std::path::PathBuf;
use termframe::widgets::HitRegions as _;
use unicode_width::UnicodeWidthChar;

#[path = "tui/chart.rs"]
mod chart;
#[path = "tui/column_browser.rs"]
mod column_browser;
#[path = "tui/directory_picker.rs"]
mod directory_picker;
pub(super) use directory_picker::Event as TuiDirectoryEvent;

#[path = "tui/diagram.rs"]
mod diagram;
#[path = "tui/keys_badge.rs"]
mod keys_badge;
#[path = "tui/layers.rs"]
mod layers;
#[path = "tui/panel.rs"]
mod live_panel;

#[path = "tui/markdown.rs"]
mod markdown;
#[path = "tui/menu.rs"]
mod menu;
#[path = "tui/nmk.rs"]
mod nmk;
#[path = "tui/nmk_settings.rs"]
mod nmk_settings;
use crate::nmk_graph;
#[path = "tui/nmk_replies.rs"]
mod nmk_replies;
#[path = "tui/nmk_terminal.rs"]
mod nmk_terminal;
#[path = "tui/pomodoro.rs"]
mod pomodoro;
#[path = "tui/quick_actions.rs"]
mod quick_actions;
use quick_actions::icons as quick_icons;
#[path = "tui/render.rs"]
mod render;
#[path = "tui/settings.rs"]
mod settings;
#[path = "tui/workflow.rs"]
mod workflow;

pub(super) use chart::TuiChartBuilt;
use chart::*;
use column_browser::*;
pub(super) use diagram::TuiDiagramBuilt;
use live_panel::*;
use markdown::*;
use menu::*;
use pomodoro::*;
use render::*;
use settings::*;
use workflow::*;

const TUI_MIN_WIDTH: u16 = 48;
const TUI_MIN_HEIGHT: u16 = 12;
const TUI_SIDEBAR_WIDTH: u16 = 27;
const TUI_COMPACT_SIDEBAR_WIDTH: u16 = 19;
const TUI_SPLITTER_SIZE: u16 = 1;
const TUI_MIN_PANE_WIDTH: u16 = 12;
const TUI_MIN_PANE_HEIGHT: u16 = 4;
const TUI_COLLAPSED_ROW_HEIGHT: u16 = 1;
const TUI_COLLAPSED_COLUMN_WIDTH: u16 = 3;
const TUI_BUSY_ANIMATION_INTERVAL: Duration = Duration::from_millis(250);

/// TUI 表单提交时创建新 Agent 的字段。
///
/// 适用场景：新增 tab、row 或 column。示例：`name=reviewer -> 新 subagent`。
#[derive(Debug, Clone)]
pub(super) struct TuiAgentFormValue {
    /// Agent 显示名称。
    pub name: String,
    /// Agent 实现类型。
    pub kind: AgentKind,
    /// 可选模型覆盖。
    pub model: String,
    /// 可选 Codex provider 覆盖。
    pub model_provider: String,
    /// 可选推理强度。
    pub effort: String,
    /// 可选 fast mode 覆盖。
    pub fast_mode: Option<bool>,
    /// 可选 Agent 工作目录。
    pub work_dir: String,
    /// 可选代码查找目录。
    pub helix_work_dir: String,
    /// 可选恢复 session id。
    pub session_id: String,
}

/// 鼠标事件要交给的嵌入终端。
#[derive(Debug, Clone)]
pub(super) enum TerminalSurface {
    /// Agent pane。
    Agent {
        /// workspace 索引。
        index: usize,
        /// Agent 槽位。
        slot: AgentSlotId,
    },
    /// workspace terminal 页。
    Workspace {
        /// workspace 索引。
        index: usize,
    },
    /// Helix 页。
    Helix {
        /// workspace 索引。
        index: usize,
    },
}

/// 把屏幕上的鼠标事件换成终端内 0 基格子（`origin` 是终端左上角），经 AppEvent 队列交给该终端。
///
/// 适用场景：横向滚轮转给子程序。示例：origin (40, 3)、事件在 (45, 5) -> column 5、row 2。
fn queue_terminal_mouse(
    app: &WorkspaceApp,
    surface: TerminalSurface,
    event: &MouseEvent,
    origin: (u16, u16),
) {
    app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::TerminalMouse {
        surface,
        kind: event.kind,
        modifiers: event.modifiers,
        column: event.column.saturating_sub(origin.0),
        row: event.row.saturating_sub(origin.1),
    }));
}

/// TUI 解析完成后投递到唯一 AppEvent 队列的业务动作。
///
/// 适用场景：右键菜单或表单确认。示例：停止 Agent -> `StopAgent`。
#[derive(Debug, Clone)]
pub(super) enum TuiAppAction {
    /// Close an informational popup. Example: acknowledge a missing Git installation.
    Acknowledge,
    /// Apply a node command to its stable workspace and actor, e.g. stop m1 from its terminal.
    ManageNmk(PathBuf, String, NmkAgentAction),
    /// Save the model and provider defaults for the addressed workspace.
    NmkWorkspaceModels(PathBuf, NmkWorkspaceModels, NmkDefaults),
    /// Apply a popup choice or column input to the still-open NMK settings table.
    NmkSettingsEdit(uiloop::OverlayId, nmk_settings::Edit),
    /// 选择 workspace。
    SelectWorkspace(usize),
    /// 选择一个 pane 及其 Agent tab。
    SelectAgent {
        /// workspace 索引。
        workspace_index: usize,
        /// Agent 行索引。
        row_index: usize,
        /// Agent 列索引。
        column_index: usize,
        /// main 或 subagent 槽位。
        slot: AgentSlotId,
    },
    /// 选择专注列表 Agent，并复用现有跨 workspace 定位逻辑。
    SelectSpotlightAgent {
        workspace_index: usize,
        slot: AgentSlotId,
    },
    /// 切换 workspace 聚焦标记。
    ToggleWorkspaceFocus(usize),
    /// Add the workspace chosen by the directory picker.
    AddWorkspace(PathBuf),
    /// Create a new Markdown file or folder on the background runtime.
    CreateDirectoryEntry {
        /// Full path of the new item.
        path: PathBuf,
        /// UI surface to update when creation completes.
        owner: directory_picker::Owner,
        /// Whether to create a file or a directory.
        kind: directory_picker::EntryKind,
    },
    /// 展开 outline 目录并触发后台刷新。
    ExpandOutlineDirectory { index: usize, key: PathBuf },
    /// 在共享 DocumentState 中打开 Markdown。
    OpenMarkdown { index: usize, path: PathBuf },
    /// 打开 Agent 输出里识别出的 URL 或路径。
    OpenTerminalOutput {
        /// workspace 索引。
        index: usize,
        /// 输出所属 Agent 槽位。
        slot: AgentSlotId,
        /// 只做语法识别、尚未分类的点击目标。
        click: TerminalOutputClick,
    },
    /// Open a reference from an NMK terminal, e.g. a worker’s source file in its own checkout.
    OpenNmkOutput(PathBuf, String, TerminalOutputClick),
    /// 在当前 Agent 工作目录打开 Helix。
    OpenWorkspaceHelix { index: usize },
    /// 保存普通 Markdown 文档。
    SaveMarkdown {
        index: usize,
        path: PathBuf,
        text: String,
    },
    /// 打开 Workflow target 并初始化共享编辑器状态。
    OpenWorkflowTarget {
        index: usize,
        target: WorkflowSelectionTarget,
    },
    /// 保存 Workflow task 或 step 片段。
    SaveWorkflowMarkdown {
        index: usize,
        target: WorkflowSelectionTarget,
        text: String,
    },
    /// 通过共享后台链修改 Workflow 项目、任务或步骤。
    WorkflowMutation {
        /// 修改所属 workspace。
        index: usize,
        /// 已校验的 Workflow 修改请求。
        request: WorkflowMutationRequest,
    },
    /// 显示已有 Workflow Agent。
    OpenWorkflowAgent {
        /// 所属 workspace。
        index: usize,
        /// 右键目标。
        target: WorkflowSelectionTarget,
    },
    /// 创建 Workflow Agent。
    AddWorkflowAgent {
        /// 所属 workspace。
        index: usize,
        /// 稳定目标和 sidecar。
        binding: WorkflowAgentBinding,
        /// 复用普通 Agent 表单值。
        value: TuiAgentFormValue,
    },
    /// 销毁 Workflow Agent。
    DestroyWorkflowAgent {
        /// 所属 workspace。
        index: usize,
        /// 稳定目标。
        target: data::WorkflowAgentTarget,
    },
    /// 修改本地 workspace 根目录。
    ChangeWorkspaceDirectory { index: usize, path: PathBuf },
    /// 确认关闭 workspace。
    CloseWorkspace(usize),
    /// 启动停止态 Agent。
    StartAgent { index: usize, slot: AgentSlotId },
    /// 停止 Agent。
    StopAgent { index: usize, slot: AgentSlotId },
    /// 重启 Agent，可选择恢复 session。
    RestartAgent {
        /// workspace 索引。
        index: usize,
        /// Agent 槽位。
        slot: AgentSlotId,
        /// 是否恢复原 session。
        resume: bool,
    },
    /// 修改专注登记等级；None 表示取消登记。
    SetSpotlight {
        /// workspace 索引。
        index: usize,
        /// Agent 槽位。
        slot: AgentSlotId,
        /// 1-3 等级或取消。
        level: Option<u8>,
    },
    /// 切换 Agent 类型并开启新 session。
    SwitchAgentKind {
        /// workspace 索引。
        index: usize,
        /// Agent 槽位。
        slot: AgentSlotId,
        /// 新 Agent 类型。
        kind: AgentKind,
    },
    /// 设置模型覆盖。
    SetAgentModel {
        index: usize,
        slot: AgentSlotId,
        value: String,
    },
    /// 设置模型 provider 覆盖。
    SetAgentModelProvider {
        index: usize,
        slot: AgentSlotId,
        value: String,
    },
    /// 设置推理强度覆盖。
    SetAgentEffort {
        index: usize,
        slot: AgentSlotId,
        value: Option<String>,
    },
    /// 设置 fast mode 覆盖。
    SetAgentFastMode {
        index: usize,
        slot: AgentSlotId,
        value: Option<bool>,
    },
    /// 设置 Agent 工作目录。
    SetAgentWorkDir {
        index: usize,
        slot: AgentSlotId,
        value: String,
    },
    /// 设置代码查找目录。
    SetAgentHelixWorkDir {
        index: usize,
        slot: AgentSlotId,
        value: String,
    },
    /// 重命名 subagent。
    RenameSubagent {
        index: usize,
        id: String,
        name: String,
    },
    /// 删除 subagent。
    RemoveSubagent { index: usize, id: String },
    /// 在既有 column 新增 subagent。
    AddAgent {
        /// workspace 索引。
        index: usize,
        /// 目标 column id。
        column_id: String,
        /// 表单值。
        value: TuiAgentFormValue,
    },
    /// 新增 row 并在其首列创建 Agent。
    AddRowWithAgent {
        index: usize,
        after_row: usize,
        value: TuiAgentFormValue,
    },
    /// 新增 column 并创建 Agent。
    AddColumnWithAgent {
        index: usize,
        row_index: usize,
        value: TuiAgentFormValue,
    },
    /// 删除 Agent row。
    RemoveRow { index: usize, row_index: usize },
    /// 删除 Agent column。
    RemoveColumn { index: usize, column_id: String },
    /// 折叠或展开 Agent row。
    SetRowCollapsed {
        index: usize,
        row_index: usize,
        collapsed: bool,
    },
    /// 折叠或展开 Agent column。
    SetColumnCollapsed {
        /// workspace 索引。
        index: usize,
        /// 行索引。
        row_index: usize,
        /// 列索引。
        column_index: usize,
        /// 新折叠状态。
        collapsed: bool,
    },
    /// 仅保留当前 Agent column 展开。
    CollapseOtherColumns {
        /// workspace 索引。
        index: usize,
        /// Agent row 索引。
        row_index: usize,
        /// 保持展开的 column 索引。
        column_index: usize,
    },
    /// 仅保留当前 Agent row 展开。
    CollapseOtherRows {
        /// workspace 索引。
        index: usize,
        /// 保持展开的 row 索引。
        row_index: usize,
    },
    /// 等宽当前 row 的 columns。
    EqualizeColumns { index: usize, row_index: usize },
    /// 等高所有 rows。
    EqualizeRows { index: usize },
    /// 在当前 column 内把 subagent tab 左移一位。
    MoveSubagentLeft {
        /// workspace 索引。
        index: usize,
        /// column 稳定 id。
        column_id: String,
        /// subagent id。
        id: String,
    },
    /// 在当前 column 内把 subagent tab 右移一位。
    MoveSubagentRight {
        /// workspace 索引。
        index: usize,
        /// column 稳定 id。
        column_id: String,
        /// subagent id。
        id: String,
    },
    /// 把 subagent tab 移到当前 column 首部。
    MoveSubagentToHead {
        /// workspace 索引。
        index: usize,
        /// column 稳定 id。
        column_id: String,
        /// subagent id。
        id: String,
    },
    /// 把 subagent tab 移到当前 column 尾部。
    MoveSubagentToTail {
        /// workspace 索引。
        index: usize,
        /// column 稳定 id。
        column_id: String,
        /// subagent id。
        id: String,
    },
    /// 把 subagent 移到同一 row 的相邻 column。
    MoveSubagentToAdjacentColumn {
        /// workspace 索引。
        index: usize,
        /// 当前 row 索引。
        row_index: usize,
        /// 当前 column 索引。
        column_index: usize,
        /// subagent id。
        id: String,
        /// `-1` 表示左侧，`1` 表示右侧。
        direction: isize,
    },
    /// 把 subagent 移到相邻 row 的第一列。
    MoveSubagentToAdjacentRow {
        /// workspace 索引。
        index: usize,
        /// 当前 row 索引。
        row_index: usize,
        /// 当前 column 索引。
        column_index: usize,
        /// subagent id。
        id: String,
        /// `-1` 表示上方，`1` 表示下方。
        direction: isize,
    },
    /// 把 subagent 移到另一个 workspace。
    MoveSubagentToWorkspace {
        /// 来源 workspace 索引。
        index: usize,
        /// subagent id。
        id: String,
        /// 目标 workspace 索引。
        target_index: usize,
    },
    /// 拖动相邻可见 columns 的分隔线。
    ResizeColumns {
        /// workspace 索引。
        index: usize,
        /// Agent row 索引。
        row_index: usize,
        /// 分隔线左侧 column 索引。
        left_index: usize,
        /// 分隔线右侧 column 索引。
        right_index: usize,
        /// 本次拖动字符差。
        delta: i16,
        /// 可见 columns 可用字符总宽度。
        content_width: u16,
    },
    /// 拖动相邻可见 rows 的分隔线。
    ResizeRows {
        /// workspace 索引。
        index: usize,
        /// 分隔线上方 row 索引。
        top_index: usize,
        /// 分隔线下方 row 索引。
        bottom_index: usize,
        /// 本次拖动字符差。
        delta: i16,
        /// 可见 rows 可用字符总高度。
        content_height: u16,
    },
    /// 展开 workspace 的所有 Agent rows/columns。
    ExpandAllAgents { index: usize },
    /// 按现有 Agent terminal 键协议提交特殊键。
    TerminalKey {
        /// workspace 索引。
        index: usize,
        /// Agent 槽位。
        slot: AgentSlotId,
        /// 白名单 terminal 键。
        key: TerminalRemoteKey,
    },
    /// 使用现有 terminal mode 处理鼠标滚轮。
    ScrollAgent {
        /// workspace 索引。
        index: usize,
        /// Agent 槽位。
        slot: AgentSlotId,
        /// 正数向上、负数向下。
        delta: i32,
        /// pane 内字符坐标。
        pointer_cell: Option<(u16, u16)>,
    },
    /// 使用现有 terminal mode 处理 workspace terminal 鼠标滚轮。
    ScrollWorkspace {
        /// workspace 索引。
        index: usize,
        /// 正数向上、负数向下。
        delta: i32,
        /// terminal 内字符坐标。
        pointer_cell: Option<(u16, u16)>,
    },
    /// 使用现有 terminal mode 处理 Helix 鼠标滚轮。
    ScrollHelix {
        /// workspace 索引。
        index: usize,
        /// 正数向上、负数向下。
        delta: i32,
        /// Helix 内字符坐标。
        pointer_cell: Option<(u16, u16)>,
    },
    /// 把主鼠标动作转发给 Helix terminal。
    HelixMouse {
        /// workspace 索引。
        index: usize,
        /// 按下、拖动或松开。
        kind: TerminalTuiMouseKind,
        /// Helix terminal 内零基字符列。
        column: u16,
        /// Helix terminal 内零基字符行。
        row: u16,
    },
    /// 把一个鼠标事件按子程序的鼠标模式原样转给嵌入终端（目前是横向滚轮）。
    TerminalMouse {
        /// 目标终端。
        surface: TerminalSurface,
        /// 事件种类，例如 `ScrollRight`。
        kind: MouseEventKind,
        /// 修饰键（Shift / Alt / Ctrl 进上报）。
        modifiers: KeyModifiers,
        /// 终端内零基字符列。
        column: u16,
        /// 终端内零基字符行。
        row: u16,
    },
    /// 开关持久化番茄钟功能。
    SetPomodoroEnabled(bool),
    /// 开关专注等级模式。
    SetSpotlightRankMode(bool),
    /// 更新持久化的番茄工作、休息和告警阈值。
    UpdatePomodoroSettings {
        /// 工作分钟数。
        work_minutes: u16,
        /// 休息分钟数。
        rest_minutes: u16,
        /// 剩余时间告警百分比。
        warning_remaining_percent: u8,
    },
    /// 更新网络代理配置，并让已打开的 PTY 重新读取环境变量。
    UpdateNetworkSettings {
        /// 是否向子进程注入代理环境变量。
        proxy_enabled: bool,
        /// HTTP、HTTPS 或 SOCKS 主代理 URL。
        proxy: String,
        /// 追加到内置规则后的 no_proxy 条目。
        no_proxy: String,
        /// 是否同时生成 HTTP(S) 与 SOCKS 代理环境变量。
        mirror_proxy_protocol: bool,
    },
}

impl TuiOverlay {
    /// Present an entry error in the native terminal modal. Example: Git 2.39 -> acknowledge.
    pub(super) fn nmk_entry_error(message: String) -> AppLayer {
        let dialog = termframe::widgets::Confirm::new(message, TuiAppAction::Acknowledge);
        AppLayer::Native(Box::new(Self(TuiLayer::Confirm(dialog))))
    }
}

impl WorkspaceApp {
    /// 应用 TUI 动作，所有可见业务状态仍由 AppEvent drain 修改。
    ///
    /// 适用场景：TUI 菜单确认。示例：`StopAgent -> stop_agent_slot`。
    pub(super) fn apply_tui_action(&mut self, ctx: &FrontendWake, action: TuiAppAction) {
        match action {
            TuiAppAction::Acknowledge => {}
            TuiAppAction::ManageNmk(path, id, action) => self
                .ctl
                .workspace
                .apply_nmk_agent_action(&path, &id, action),
            TuiAppAction::NmkSettingsEdit(parent, edit) => {
                if let Some(TuiLayer::NmkSettings(table)) = self.tui_layer_mut(parent) {
                    table.apply(edit);
                    self.ctl.mark_render_dirty();
                }
            }
            TuiAppAction::NmkWorkspaceModels(path, models, defaults) => {
                self.ctl.workspace.apply_nmk_defaults(defaults);
                self.ctl.workspace.apply_nmk_workspace_models(&path, models);
            }
            TuiAppAction::SelectWorkspace(index) => self.ctl.switch_workspace(index),
            TuiAppAction::SelectAgent {
                workspace_index,
                row_index,
                column_index,
                slot,
            } => {
                self.ctl.switch_workspace(workspace_index);
                if let Some(workspace) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(workspace_index)
                    .map(|slot| &mut slot.data)
                    && let Some(column) = workspace
                        .agent_rows
                        .get_mut(row_index)
                        .and_then(|row| row.columns.get_mut(column_index))
                {
                    column.active_slot = slot.to_column_slot();
                }
                self.ctl
                    .set_agent_focus(workspace_index, row_index, column_index);
                self.ctl
                    .set_active_agent_slot(workspace_index, slot.clone());
                self.ctl.ensure_agent_terminal_host(workspace_index, &slot);
            }
            TuiAppAction::SelectSpotlightAgent {
                workspace_index,
                slot,
            } => {
                self.ctl
                    .prepare_spotlight_workspace(workspace_index, slot.clone());
                self.ctl.ensure_agent_terminal_host(workspace_index, &slot);
            }
            TuiAppAction::ToggleWorkspaceFocus(index) => self.ctl.toggle_workspace_focus(index),
            TuiAppAction::AddWorkspace(path) => {
                let existing = self
                    .ctl
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| (slot.id, slot.data.path.clone()))
                    .collect();
                self.ctl
                    .spawn_workspace_add_task(path, self.ctl.default_agent_kind, existing);
            }
            TuiAppAction::CreateDirectoryEntry { path, owner, kind } => {
                directory_picker::spawn_create(self, path, owner, kind);
            }
            TuiAppAction::ExpandOutlineDirectory { index, key } => {
                if let Some(workspace) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.data)
                {
                    set_outline_directory_expanded(&mut workspace.outline, &key);
                }
                self.ctl
                    .spawn_outline_refresh_tasks(BTreeSet::from([index]));
            }
            TuiAppAction::OpenMarkdown { index, path } => {
                self.ctl.switch_workspace(index);
                self.ctl.open_file_now(path);
            }
            TuiAppAction::OpenTerminalOutput { index, slot, click } => {
                if index != self.ctl.active_workspace() {
                    // 触发条件：Spotlight pane 指向非当前 workspace 的 Agent。
                    // 不能丢弃点击：pane 已可见且用户明确点击了它的输出。
                    // 先复用跨 workspace 定位，防止分类结果因 active 不同被忽略。
                    self.ctl.prepare_spotlight_workspace(index, slot.clone());
                }
                match click {
                    TerminalOutputClick::PathCandidate(click) => {
                        let Some(workspace) = self.ctl.agent_metadata_for_slot(index, &slot) else {
                            return;
                        };
                        let helix_work_dir = self.ctl.agent_slot_helix_work_dir(index, &slot);
                        self.ctl.spawn_tui_terminal_output_path_classify_task(
                            index,
                            click,
                            helix_work_dir,
                            workspace,
                        );
                    }
                    click => {
                        self.queue_frontend_event(AppEvent::Workspace(
                            WorkspaceEvent::TerminalOutputPathClassified {
                                ws: self
                                    .ctl
                                    .workspace
                                    .slots
                                    .get(index)
                                    .map_or(shared::NO_WORKSPACE, |slot| slot.id),
                                click,
                                helix_work_dir: None,
                                origin: TerminalOutputClickOrigin::Tui,
                            },
                        ));
                    }
                }
            }
            TuiAppAction::OpenNmkOutput(path, id, click) => {
                let index = self.ctl.active_workspace();
                let Some(ws) = self.ctl.current_workspace().filter(|ws| ws.path == path) else {
                    return;
                };
                let dir = ws.nmk.agent_config(&id).helix_work_dir.clone();
                if let TerminalOutputClick::PathCandidate(file) = click {
                    let mut metadata = TerminalWorkspaceMetadata::from_workspace(ws);
                    metadata.agent_work_dir = dir
                        .clone()
                        .or_else(|| ws.nmk.worktrees.get(&id).map(|tree| tree.cwd.clone()));
                    metadata.helix_work_dir =
                        ws.nmk.worktrees.get(&id).map(|tree| tree.cwd.clone());
                    self.ctl
                        .spawn_tui_terminal_output_path_classify_task(index, file, dir, metadata);
                } else {
                    self.queue_frontend_event(AppEvent::Workspace(
                        WorkspaceEvent::TerminalOutputPathClassified {
                            ws: self.ctl.active_workspace_id(),
                            click,
                            helix_work_dir: dir,
                            origin: TerminalOutputClickOrigin::Tui,
                        },
                    ));
                }
            }
            TuiAppAction::OpenWorkspaceHelix { index } => {
                self.ctl.switch_workspace(index);
                self.ctl.open_workspace_helix_drawer();
            }
            TuiAppAction::SaveMarkdown { index, path, text } => {
                self.ctl.switch_workspace(index);
                let loaded = self
                    .ctl
                    .workspace
                    .slots
                    .get(index)
                    .map(|slot| &slot.document)
                    .is_some_and(|document| {
                        document.path.as_ref() == Some(&path) && document.loading_path.is_none()
                    });
                if !loaded {
                    self.ctl.open_file_now(path);
                    return;
                }
                if let Some(document) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.document)
                {
                    document.text = text;
                }
                self.ctl.save_active_document();
            }
            TuiAppAction::OpenWorkflowTarget { index, target } => {
                self.ctl.switch_workspace(index);
                self.ctl.open_workflow_target_now(target);
            }
            TuiAppAction::SaveWorkflowMarkdown {
                index,
                target,
                text,
            } => {
                self.ctl.switch_workspace(index);
                self.ctl.open_workflow_target_now(target.clone());
                if let Some(state) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.workflow)
                {
                    match &target {
                        WorkflowSelectionTarget::Task { .. } => {
                            if let Some(editor) = state.task_editor.as_mut() {
                                editor.task_text = text;
                            }
                        }
                        WorkflowSelectionTarget::Step { .. } => {
                            if let Some(editor) = state.editor.as_mut() {
                                editor.step_text = text;
                            }
                        }
                        WorkflowSelectionTarget::WorkspaceRoot { .. }
                        | WorkflowSelectionTarget::Project { .. } => return,
                    }
                }
                self.ctl.save_active_workflow_step(None);
            }
            TuiAppAction::WorkflowMutation { index, request } => {
                self.ctl.switch_workspace(index);
                self.ctl.request_workflow_mutation(request);
            }
            TuiAppAction::OpenWorkflowAgent { index, target } => {
                self.ctl.switch_workspace(index);
                self.ctl.request_workflow_agent(target);
            }
            TuiAppAction::AddWorkflowAgent {
                index,
                binding,
                value,
            } => {
                self.ctl.switch_workspace(index);
                self.add_tui_workflow_agent(ctx, index, binding, value);
            }
            TuiAppAction::DestroyWorkflowAgent { index, target } => {
                self.ctl.destroy_workflow_agent(index, &target);
            }
            TuiAppAction::ChangeWorkspaceDirectory { index, path } => {
                let Some(workspace) = self.ctl.workspace.slots.get(index).map(|slot| &slot.data)
                else {
                    return;
                };
                let old_path = workspace.path.clone();
                let kind = workspace.agent_kind;
                let existing = self
                    .ctl
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| (slot.id, slot.data.path.clone()))
                    .collect();
                let ws = self.ctl.workspace.slots[index].id;
                self.ctl
                    .spawn_workspace_directory_change_task(ws, old_path, path, kind, existing);
            }
            TuiAppAction::CloseWorkspace(index) => self.ctl.close_workspace(index),
            TuiAppAction::StartAgent { index, slot } => self.ctl.start_agent_slot(index, slot),
            TuiAppAction::StopAgent { index, slot } => self.ctl.stop_agent_slot(index, slot),
            TuiAppAction::RestartAgent {
                index,
                slot,
                resume,
            } => self.ctl.restart_agent_slot(index, slot, resume),
            TuiAppAction::SetSpotlight { index, slot, level } => match level {
                Some(level) => self.ctl.set_agent_spotlight_level(index, slot, level),
                None => self.ctl.remove_agent_spotlight(index, slot),
            },
            TuiAppAction::SwitchAgentKind { index, slot, kind } => {
                self.ctl.switch_agent_slot_kind(index, slot, kind)
            }
            TuiAppAction::SetAgentModel { index, slot, value } => {
                self.ctl.set_agent_slot_model(index, slot, value)
            }
            TuiAppAction::SetAgentModelProvider { index, slot, value } => {
                self.ctl.set_agent_slot_model_provider(index, slot, value)
            }
            TuiAppAction::SetAgentEffort { index, slot, value } => {
                self.ctl.set_agent_slot_effort(index, slot, value)
            }
            TuiAppAction::SetAgentFastMode { index, slot, value } => {
                self.ctl.set_agent_slot_fast_mode(index, slot, value)
            }
            TuiAppAction::SetAgentWorkDir { index, slot, value } => {
                self.ctl.set_agent_slot_work_dir(index, slot, value)
            }
            TuiAppAction::SetAgentHelixWorkDir { index, slot, value } => {
                self.ctl.set_agent_slot_helix_work_dir(index, slot, value)
            }
            TuiAppAction::RenameSubagent { index, id, name } => {
                self.ctl.rename_subagent(index, &id, name)
            }
            TuiAppAction::RemoveSubagent { index, id } => self.ctl.remove_subagent(index, &id),
            TuiAppAction::AddAgent {
                index,
                column_id,
                value,
            } => self.add_tui_agent(ctx, index, column_id, value),
            TuiAppAction::AddRowWithAgent {
                index,
                after_row,
                value,
            } => {
                if let Some(column_id) = self.ctl.add_agent_row(index, after_row) {
                    self.add_tui_agent(ctx, index, column_id, value);
                }
            }
            TuiAppAction::AddColumnWithAgent {
                index,
                row_index,
                value,
            } => {
                if let Some(column_id) = self.ctl.add_agent_column(index, row_index) {
                    self.add_tui_agent(ctx, index, column_id, value);
                }
            }
            TuiAppAction::RemoveRow { index, row_index } => {
                self.ctl.remove_agent_row(index, row_index)
            }
            TuiAppAction::RemoveColumn { index, column_id } => {
                self.ctl.remove_agent_column(index, &column_id)
            }
            TuiAppAction::SetRowCollapsed {
                index,
                row_index,
                collapsed,
            } => self
                .ctl
                .set_agent_row_collapsed(index, row_index, collapsed),
            TuiAppAction::SetColumnCollapsed {
                index,
                row_index,
                column_index,
                collapsed,
            } => self
                .ctl
                .set_agent_column_collapsed(index, row_index, column_index, collapsed),
            TuiAppAction::CollapseOtherColumns {
                index,
                row_index,
                column_index,
            } => self
                .ctl
                .collapse_other_agent_columns(index, row_index, column_index),
            TuiAppAction::CollapseOtherRows { index, row_index } => {
                self.ctl.collapse_other_agent_rows(index, row_index)
            }
            TuiAppAction::EqualizeColumns { index, row_index } => {
                self.ctl.equalize_agent_columns(index, row_index)
            }
            TuiAppAction::EqualizeRows { index } => self.ctl.equalize_agent_rows(index),
            TuiAppAction::MoveSubagentLeft {
                index,
                column_id,
                id,
            } => self.ctl.move_subagent_left(index, &column_id, &id),
            TuiAppAction::MoveSubagentRight {
                index,
                column_id,
                id,
            } => self.ctl.move_subagent_right(index, &column_id, &id),
            TuiAppAction::MoveSubagentToHead {
                index,
                column_id,
                id,
            } => self.ctl.move_subagent_to_head(index, &column_id, &id),
            TuiAppAction::MoveSubagentToTail {
                index,
                column_id,
                id,
            } => self.ctl.move_subagent_to_tail(index, &column_id, &id),
            TuiAppAction::MoveSubagentToAdjacentColumn {
                index,
                row_index,
                column_index,
                id,
                direction,
            } => self.ctl.move_subagent_to_adjacent_column(
                index,
                row_index,
                column_index,
                &id,
                direction,
            ),
            TuiAppAction::MoveSubagentToAdjacentRow {
                index,
                row_index,
                column_index,
                id,
                direction,
            } => self.ctl.move_subagent_to_adjacent_row(
                index,
                row_index,
                column_index,
                &id,
                direction,
            ),
            TuiAppAction::MoveSubagentToWorkspace {
                index,
                id,
                target_index,
            } => self
                .ctl
                .move_subagent_to_workspace(index, &id, target_index),
            TuiAppAction::ResizeColumns {
                index,
                row_index,
                left_index,
                right_index,
                delta,
                content_width,
            } => self.resize_tui_agent_columns(
                index,
                row_index,
                left_index,
                right_index,
                delta,
                content_width,
            ),
            TuiAppAction::ResizeRows {
                index,
                top_index,
                bottom_index,
                delta,
                content_height,
            } => self.resize_tui_agent_rows(index, top_index, bottom_index, delta, content_height),
            TuiAppAction::ExpandAllAgents { index } => {
                if let Some(workspace) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.data)
                {
                    panegrid::expand_all(&mut workspace.agent_rows);
                }
                self.ctl.normalize_agent_focus(index);
                self.ctl.persist_workspaces();
                self.ctl.request_app_repaint();
            }
            TuiAppAction::TerminalKey { index, slot, key } => {
                if matches!(key, TerminalRemoteKey::Enter) {
                    // The TUI sends Enter here, not as bytes: it still ends the plain agent's
                    // prompt line for its `ok` check (`gsdv spec` writes).
                    self.ctl
                        .workspace
                        .spec_agent_slot_input(index, &slot, b"\r");
                }
                self.ctl.ensure_agent_terminal_host(index, &slot);
                if let Some(host) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.terminals)
                    .and_then(|hosts| hosts.agents.get_mut(&slot))
                    .and_then(|host_slot| host_slot.host.as_mut())
                {
                    host.send_remote_key_direct(key);
                }
            }
            TuiAppAction::ScrollAgent {
                index,
                slot,
                delta,
                pointer_cell,
            } => {
                if let Some(host) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.terminals)
                    .and_then(|hosts| hosts.agents.get_mut(&slot))
                    .and_then(|host_slot| host_slot.host.as_mut())
                {
                    host.scroll_direct(delta, pointer_cell);
                }
            }
            TuiAppAction::ScrollWorkspace {
                index,
                delta,
                pointer_cell,
            } => {
                if let Some(host) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.terminals)
                    .and_then(|hosts| hosts.workspace.as_mut())
                {
                    host.scroll_direct(delta, pointer_cell);
                }
            }
            TuiAppAction::ScrollHelix {
                index,
                delta,
                pointer_cell,
            } => {
                if let Some(host) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.terminals)
                    .and_then(|hosts| hosts.helix.as_mut())
                {
                    host.scroll_direct(delta, pointer_cell);
                }
            }
            TuiAppAction::HelixMouse {
                index,
                kind,
                column,
                row,
            } => {
                if let Some(host) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.terminals)
                    .and_then(|hosts| hosts.helix.as_mut())
                {
                    host.send_tui_primary_mouse_direct(kind, column, row);
                }
            }
            TuiAppAction::TerminalMouse {
                surface,
                kind,
                modifiers,
                column,
                row,
            } => {
                let host = match surface {
                    TerminalSurface::Agent { index, slot } => self
                        .ctl
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.terminals)
                        .and_then(|hosts| hosts.agents.get_mut(&slot))
                        .and_then(|host_slot| host_slot.host.as_mut()),
                    TerminalSurface::Workspace { index } => self
                        .ctl
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.terminals)
                        .and_then(|hosts| hosts.workspace.as_mut()),
                    TerminalSurface::Helix { index } => self
                        .ctl
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.terminals)
                        .and_then(|hosts| hosts.helix.as_mut()),
                };
                if let Some(host) = host {
                    host.send_tui_mouse_direct(kind, modifiers, column, row);
                }
            }
            TuiAppAction::SetPomodoroEnabled(enabled) => {
                self.ctl.runtime_settings.pomodoro_enabled = enabled;
                self.ctl.pending_runtime_settings_save = true;
                self.ctl.pomodoro.start_working(Instant::now());
                self.ctl.sync_pomodoro_overlay();
                self.ctl.request_app_repaint();
            }
            TuiAppAction::SetSpotlightRankMode(enabled) => {
                self.ctl.set_spotlight_rank_mode(enabled)
            }
            TuiAppAction::UpdatePomodoroSettings {
                work_minutes,
                rest_minutes,
                warning_remaining_percent,
            } => {
                self.ctl.runtime_settings.pomodoro_work_minutes =
                    work_minutes.clamp(data::MIN_POMODORO_MINUTES, data::MAX_POMODORO_MINUTES);
                self.ctl.runtime_settings.pomodoro_rest_minutes =
                    rest_minutes.clamp(data::MIN_POMODORO_MINUTES, data::MAX_POMODORO_MINUTES);
                self.ctl.runtime_settings.pomodoro_warning_remaining_percent =
                    warning_remaining_percent.clamp(
                        data::MIN_POMODORO_WARNING_REMAINING_PERCENT,
                        data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
                    );
                self.ctl.pending_runtime_settings_save = true;
                self.ctl.sync_pomodoro_overlay();
                self.ctl.request_app_repaint();
            }
            TuiAppAction::UpdateNetworkSettings {
                proxy_enabled,
                proxy,
                no_proxy,
                mirror_proxy_protocol,
            } => {
                let settings = NetworkSettings {
                    proxy_enabled,
                    proxy,
                    no_proxy,
                    mirror_proxy_protocol,
                };
                if self.ctl.workspace.network_settings == settings {
                    return;
                }
                self.ctl.workspace.network_settings = settings;
                self.ctl.pending_network_settings_save = true;
                // 代理只在创建子进程时进入环境；重启已打开 host 才能立即生效。
                self.ctl.restart_open_terminal_hosts_for_network_settings();
                self.ctl.request_app_repaint();
            }
        }
    }

    /// 按 TUI 字符增量调整相邻 Agent 列宽，保持 GUI 共用的归一化权重。
    fn resize_tui_agent_columns(
        &mut self,
        index: usize,
        row_index: usize,
        left_index: usize,
        right_index: usize,
        delta: i16,
        content_width: u16,
    ) {
        let Some(row) = self
            .ctl
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            .and_then(|workspace| workspace.agent_rows.get_mut(row_index))
        else {
            return;
        };
        if panegrid::drag_columns(
            row,
            left_index,
            right_index,
            delta,
            content_width,
            TUI_MIN_PANE_WIDTH,
        ) {
            self.ctl.persist_workspaces();
            self.ctl.request_app_repaint();
        }
    }

    /// 按 TUI 字符增量调整相邻 Agent 行高。
    fn resize_tui_agent_rows(
        &mut self,
        index: usize,
        top_index: usize,
        bottom_index: usize,
        delta: i16,
        content_height: u16,
    ) {
        let Some(workspace) = self
            .ctl
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        if panegrid::drag_rows(
            &mut workspace.agent_rows,
            top_index,
            bottom_index,
            delta,
            content_height,
            TUI_MIN_PANE_HEIGHT,
        ) {
            self.ctl.persist_workspaces();
            self.ctl.request_app_repaint();
        }
    }

    /// 规范化 TUI 新 Agent 表单并复用现有新增逻辑。
    ///
    /// 适用场景：TUI 表单提交。示例：空 model -> None。
    fn add_tui_agent(
        &mut self,
        ctx: &FrontendWake,
        index: usize,
        column_id: String,
        value: TuiAgentFormValue,
    ) {
        let optional = |value: String| {
            let value = value.trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let work_dir = optional(value.work_dir)
            .and_then(|path| data::normalize_stored_agent_work_dir(Some(PathBuf::from(path))));
        let helix_work_dir = optional(value.helix_work_dir)
            .and_then(|path| data::normalize_stored_helix_work_dir(Some(PathBuf::from(path))));
        let effort =
            optional(value.effort).filter(|effort| value.kind.supports_effort(effort.as_str()));
        self.ctl.add_subagent(
            index,
            column_id,
            value.name.trim().to_string(),
            value.kind,
            optional(value.model),
            value
                .kind
                .supports_model_provider()
                .then(|| optional(value.model_provider))
                .flatten(),
            effort,
            value
                .kind
                .supports_fast_mode()
                .then_some(value.fast_mode)
                .flatten(),
            work_dir,
            helix_work_dir,
            optional(value.session_id),
        );
    }

    /// 规范化 TUI 表单并创建不进入普通布局的 Workflow Agent。
    ///
    /// 适用场景：Workflow 右键 Agent 后提交复用表单。例：Step -> task sidecar + terminal host。
    fn add_tui_workflow_agent(
        &mut self,
        ctx: &FrontendWake,
        index: usize,
        binding: WorkflowAgentBinding,
        value: TuiAgentFormValue,
    ) {
        let optional = |value: String| {
            let value = value.trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let work_dir = optional(value.work_dir)
            .and_then(|path| data::normalize_stored_agent_work_dir(Some(PathBuf::from(path))));
        let helix_work_dir = optional(value.helix_work_dir)
            .and_then(|path| data::normalize_stored_helix_work_dir(Some(PathBuf::from(path))));
        let effort =
            optional(value.effort).filter(|effort| value.kind.supports_effort(effort.as_str()));
        self.ctl.add_workflow_agent(
            index,
            binding,
            value.name.trim().to_string(),
            value.kind,
            optional(value.model),
            value
                .kind
                .supports_model_provider()
                .then(|| optional(value.model_provider))
                .flatten(),
            effort,
            value
                .kind
                .supports_fast_mode()
                .then_some(value.fast_mode)
                .flatten(),
            work_dir,
            helix_work_dir,
            optional(value.session_id),
        );
    }
}

/// 启动不创建 egui 窗口的原生终端工作台。
///
/// 适用场景：SSH 后运行 `gsdv tui --fps 4`。示例：4 -> 每秒最多四次输出。
pub fn run_tui(fps: u16) -> Result<()> {
    let mut agent_launch = resolved_agent_launch_config();
    if !agent_launch.kind_explicit {
        agent_launch.kind = data::load_default_agent_kind().unwrap_or_else(|| {
            let kind = default_agent_kind_from_available_commands();
            data::save_default_agent_kind(kind);
            kind
        });
    }
    let data = data::load_initial_gui_data(agent_launch.kind);
    let mut app = WorkspaceApp::new(data, agent_launch);
    let ctx = FrontendWake::new(
        app.app_event_tx.coalescer(|| AppEvent::FrontendWake),
        app.ctl.workspace.background_runtime.handle().clone(),
    );
    app.set_tui_page(Page::Agents);
    app.attach_frontend_runtime(&ctx);

    let mut session = termframe::Session::builder()
        // 切回终端窗口是文件检查时机。
        .focus_change(true)
        .enter()
        .context("failed to enter TUI terminal mode")?;
    let mut state = TuiState::new(fps, session.size(), session.capabilities());
    let result = state.run(session.writer(), &mut app, &ctx);
    app.ctl.flush_workspace_store_on_exit();
    result
}

/// TUI 每批消费事件的时间上限：有待渲染且帧到点时会更早停下去出帧。
const TUI_EVENT_BUDGET: Duration = Duration::from_millis(200);

/// TUI 前端接入 uiloop 的适配：持有循环期间需要的全部可变状态。
struct TuiLoop<'a> {
    tui: &'a mut TuiState,
    app: &'a mut WorkspaceApp,
    ctx: &'a FrontendWake,
    stdout: &'a mut Stdout,
    /// 输入处理或绘制失败：结束循环后返回给调用方。
    error: Option<anyhow::Error>,
}

impl TuiLoop<'_> {
    fn fail(&mut self, error: anyhow::Error, loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        self.error = Some(error);
        loop_ctx.quit();
    }
}

impl uiloop::Handler<AppEvent> for TuiLoop<'_> {
    fn handle(&mut self, event: AppEvent, loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        match event {
            AppEvent::FrontendWake => self.ctx.reset(),
            AppEvent::Workspace(WorkspaceEvent::MoveImageGallery(id, delta)) => {
                if self.app.ctl.top_input_layer() == Some((id, LayerKind::ImageGallery)) {
                    self.app.ctl.move_image_gallery(id, delta);
                }
            }
            AppEvent::Workspace(WorkspaceEvent::CloseOverlay(id))
                if self.app.ctl.layer_id(LayerKind::ImageGallery) == Some(id) =>
            {
                if self.app.ctl.top_input_layer() == Some((id, LayerKind::ImageGallery)) {
                    self.app.ctl.close_image_gallery(id);
                }
            }
            AppEvent::TuiInput(input) => match self.tui.handle_event(input, self.app) {
                Ok(false) => {}
                Ok(true) => loop_ctx.quit(),
                Err(error) => self.fail(error, loop_ctx),
            },
            AppEvent::Workspace(WorkspaceEvent::TerminalOutputPathClassified {
                ws,
                click,
                helix_work_dir,
                origin: TerminalOutputClickOrigin::Tui,
            }) => {
                if ws == self.app.ctl.active_workspace_id() {
                    if let Some(path) = self.app.apply_classified_tui_terminal_output_click(
                        self.ctx,
                        click,
                        helix_work_dir,
                    ) {
                        let browser = &mut self.tui.directory_browser;
                        if browser.workspace != Some(ws) {
                            *browser = DirectoryBrowser::default();
                            browser.workspace = Some(ws);
                        }
                        browser.selected_file = Some(path);
                        browser.content_scroll = 0;
                    }
                    self.tui.dirty = true;
                }
            }
            AppEvent::TuiDirectory(event) => self.tui.directory_event(event, self.app),
            AppEvent::TuiChartBuilt(built) => {
                self.tui.apply_chart_built(built, &self.app.chart_deps)
            }
            AppEvent::TuiDiagramBuilt(built) => {
                self.tui.apply_diagram_built(built, &self.app.chart_deps)
            }
            AppEvent::ChartFilesChanged {
                owner: chart_deps::ChartDepOwner::Tui { workbench },
                ids,
            } => self
                .tui
                .apply_chart_files_changed(workbench, ids, &self.app.chart_deps),
            AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Canvas(path, action)))
                if self.app.tui_nmk_active()
                    && self
                        .app
                        .ctl
                        .current_workspace()
                        .is_some_and(|ws| ws.path == path)
                    && matches!(
                        action,
                        gsdv_core::nmk_canvas::NmkCanvasAction::Select(_)
                            | gsdv_core::nmk_canvas::NmkCanvasAction::PreviewStep(_)
                            | gsdv_core::nmk_canvas::NmkCanvasAction::ActivateManager(_)
                    ) =>
            {
                self.tui
                    .apply_hit_action(HitAction::NmkCanvas(path, action), 0, 0, self.app);
            }
            AppEvent::TuiTerminalOutput => {
                // 先 reset 再在出帧时读取最新输出，之后的输出会再投递一次。
                if let Some((_, notify)) = &self.tui.terminal_output_notify {
                    notify.reset();
                }
                self.tui.terminal_output_pending = true;
            }
            event => {
                crate::workspace::perf_log::count("app.drain_event");
                let selected_terminal_updated =
                    match &event {
                        AppEvent::Workspace(WorkspaceEvent::Nmk(
                            RuntimeEvent::TerminalSpawned(path, id, ..),
                        ))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::TerminalError(
                            path,
                            id,
                            ..,
                        )))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::TerminalEvent(
                            path,
                            id,
                            ..,
                        ))) => self
                            .app
                            .ctl
                            .current_workspace()
                            .filter(|ws| ws.path == *path)
                            .and_then(|ws| self.app.ctl.workspace.nmk_view(&ws.path))
                            .is_some_and(|view| view.selected.as_deref() == Some(id.as_str())),
                        _ => false,
                    };
                let workflow_updated = matches!(
                    &event,
                    AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Mode(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Canvas(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Close(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::AgentAction(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::WorkspaceModels(
                            ..
                        )))
                        | AppEvent::TuiAction(
                            TuiAppAction::NmkWorkspaceModels(..) | TuiAppAction::ManageNmk(..)
                        )
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Request(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::DiscardDraft(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::ContinueBlock(..)))
                        | AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::SuiteDone(..)))
                        | AppEvent::Workspace(WorkspaceEvent::WorkspaceStoreSaved(..))
                        | AppEvent::Workspace(WorkspaceEvent::WorkflowTreeLoaded { .. })
                ) || matches!(&event, AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::TerminalEvent(path, _, _, state)))
                    if state.kind == TerminalRuntimeEventKind::StateChanged
                        && self.app.ctl.current_workspace().is_some_and(|ws| ws.path == *path));
                let mode_checked = matches!(
                    &event,
                    AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::ModeChecked(..)))
                );
                let leaving_nmk = matches!(
                    &event,
                    AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Mode(..)))
                ) && self.app.tui_nmk_active();
                self.app.handle_app_event(self.ctx, event);
                self.tui.dirty |= mode_checked
                    || leaving_nmk
                    || ((workflow_updated || selected_terminal_updated)
                        && self.app.tui_nmk_active());
            }
        }
        // Core tails run before the next event or frame sees the new state.
        self.app.apply_effects(self.ctx);
    }

    fn batch_start(&mut self, _loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        self.app.enqueue_update_events();
    }

    /// 本批事件处理完：同步 TUI 派生状态，决定是否出帧，安排下一个截止时间。
    fn batch_end(&mut self, loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        let (tui, app, ctx) = (&mut *self.tui, &mut *self.app, self.ctx);
        tui.sync_spotlight_rank_target(app);
        tui.sync_image_gallery_layer(app);
        // 切换工作区 / 视图是检查时机：路由或 NMK 视图（F7、换仓库树、开关回复区）变了就检查（O-71）。
        app.ctl.queue_route_file_check(tui.nmk.view_key());
        app.ctl.process_workspace_store_writer();
        tui.sync_layout_and_terminals(app, ctx);
        tui.sync_markdown_workbenches(app);
        tui.finish_pending_markdown_navigation(app);
        tui.request_markdown_images(app);
        tui.request_markdown_charts(app);
        tui.sync_live_panel(app);
        tui.refresh_chart_animation();
        tui.refresh_state_fingerprint(app);
        tui.refresh_pomodoro_countdown(app);
        tui.refresh_busy_animation(app);
        // Sync passes above may call ctl methods directly; their effects land before the frame.
        app.apply_effects(ctx);
        // AppEvent handler 的渲染请求（例如 PTY 输出）：终端内容在出帧时才编码。
        if std::mem::take(&mut app.ctl.render_dirty) {
            tui.terminal_output_pending = true;
        }
        if tui.dirty || tui.terminal_output_pending {
            loop_ctx.mark_render_dirty();
        }
        // 业务截止时间与 GUI 一样至少间隔一帧：到期项没被消费也不会空转。
        let frame_interval = Duration::from_secs_f64(1.0 / f64::from(tui.fps.max(1)));
        for delay in [
            app.ctl
                .next_update_delay()
                .map(|delay| delay.max(frame_interval)),
            tui.next_busy_animation_delay(app),
            tui.next_pomodoro_countdown_delay(app),
        ]
        .into_iter()
        .flatten()
        {
            loop_ctx.wake_after(delay);
        }
        // 图表动画：只为可见图表安排下一帧，出帧频率仍受 --fps 上限约束。
        if let Some(at) = tui.next_chart_frame() {
            loop_ctx.wake_at(at);
        }
        // Live Panel：图表动画与运行时长时钟。
        if let Some(at) = tui.next_live_panel_frame(app) {
            loop_ctx.wake_at(at);
        }
    }
}

impl uiloop::App<AppEvent> for TuiLoop<'_> {
    fn render(&mut self, loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        // PTY damage 会在 emulator 内累积；只在真正出帧时编码。
        self.tui.terminal_output_pending = false;
        self.tui.refresh_terminal_updates(self.app);
        if !self.tui.dirty {
            // 输出通知后 damage 为空：没有画面，不占用帧时间片。
            loop_ctx.skip_frame();
            return;
        }
        if self.tui.native_selection.freezes_output() {
            // 宿主终端原生选区期间冻结输出；选区结束的输入事件会重新标脏。
            loop_ctx.skip_frame();
            return;
        }
        if let Err(error) = self.tui.draw(self.stdout, self.app) {
            self.fail(error, loop_ctx);
        }
        // Drawing may call ctl methods directly; their effects must not outlive the frame.
        self.app.apply_effects(self.ctx);
        debug_assert!(
            !self.app.ctl.has_effects(),
            "core effects must not outlive the frame"
        );
        // 数据更新的 morph 在绘制（布局）时才开始，`batch_end` 当时还看不到它：出帧后再按可见
        // 图表的下一帧安排唤醒，否则第二帧要等别的事件，动画直接跳到终态。
        if let Some(at) = self.tui.next_chart_frame() {
            loop_ctx.wake_at(at);
        }
        if let Some(at) = self.tui.next_live_panel_frame(self.app) {
            loop_ctx.wake_at(at);
        }
    }
}

/// 解析 GUI/TUI 共用的 Agent 启动参数。
///
/// 适用场景：两种入口保持默认 Agent 一致。示例：`--agent claude -> Claude`。
fn resolved_agent_launch_config() -> AgentLaunchConfig {
    AgentLaunchConfig::from_env_args()
}

/// workspace 与 Agent 的稳定 TUI 路由键。
///
/// 适用场景：pane cache 和输入目标。示例：workspace 2 的 main。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct AgentTarget {
    /// workspace vector 索引。
    workspace_index: usize,
    /// main 或 subagent。
    slot: AgentSlotId,
}

/// 一个终端 pane 在屏幕上的字符矩形。
type TuiRect = termframe::Rect;

/// 宿主终端原生文本选择期间的 TUI 画面提交状态。
type NativeSelectionState = termframe::widgets::NativeSelection;

/// 一个可见 Agent pane 的布局描述。
///
/// 适用场景：普通 row/col 或专注单 pane。示例：column.active_slot -> target。
#[derive(Debug, Clone)]
struct PaneLayout {
    /// pane 外框。
    rect: TuiRect,
    /// 当前活动 Agent。
    target: AgentTarget,
    /// workspace Agent 行索引。
    row_index: usize,
    /// workspace Agent 列索引。
    column_index: usize,
    /// column 稳定 id。
    column_id: String,
    /// header 中的所有 tab。
    tabs: Vec<AgentSlotId>,
}

/// Agent grid 中一个可点击的折叠恢复区。
///
/// 适用场景：折叠 row/column 后保留返回入口。示例：点击 `[>]` -> 展开 column 2。
#[derive(Debug, Clone, PartialEq, Eq)]
struct LayoutRestoreRegion {
    /// 恢复区占用的字符矩形。
    rect: TuiRect,
    /// 点击后恢复的布局项。
    target: LayoutRestoreTarget,
}

/// 折叠恢复区对应的持久化布局项。
///
/// 适用场景：将 TUI 点击转成现有 `TuiAppAction`。示例：Row 1 -> `SetRowCollapsed(false)`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayoutRestoreTarget {
    /// 恢复一个 Agent row。
    Row {
        /// workspace 索引。
        workspace_index: usize,
        /// row 索引。
        row_index: usize,
    },
    /// 恢复一个 Agent column。
    Column {
        /// workspace 索引。
        workspace_index: usize,
        /// row 索引。
        row_index: usize,
        /// column 索引。
        column_index: usize,
    },
}

/// Agent grid 的可见 pane 与折叠恢复区。
///
/// 适用场景：一次布局计算同时供 PTY resize 和恢复控件使用。示例：1 pane + 2 collapsed columns。
#[derive(Debug, Default)]
struct AgentPaneLayout {
    /// 需要渲染并启动 terminal 的 pane。
    panes: Vec<PaneLayout>,
    /// 不启动 terminal 的折叠恢复区。
    restore_regions: Vec<LayoutRestoreRegion>,
}

/// 可拖动 row/column 分隔线的业务目标。
///
/// 适用场景：绘制阶段生成命中区，鼠标按下后转为拖动状态。
#[derive(Debug, Clone, PartialEq, Eq)]
enum SplitterTarget {
    /// 同一 row 内相邻可见 columns。
    Columns {
        /// workspace 索引。
        workspace_index: usize,
        /// Agent row 索引。
        row_index: usize,
        /// 左侧 column 索引。
        left_index: usize,
        /// 右侧 column 索引。
        right_index: usize,
        /// 不含 splitter 的可用字符宽度。
        content_width: u16,
    },
    /// 相邻可见 rows。
    Rows {
        /// workspace 索引。
        workspace_index: usize,
        /// 上方 row 索引。
        top_index: usize,
        /// 下方 row 索引。
        bottom_index: usize,
        /// 不含 splitter 的可用字符高度。
        content_height: u16,
    },
}

/// 一个 splitter 的屏幕命中矩形和调整目标。
///
/// 适用场景：鼠标左键按下。示例：竖线命中 -> Columns。
#[derive(Debug, Clone)]
struct SplitterRegion {
    /// splitter 占用的字符矩形。
    rect: TuiRect,
    /// splitter 对应的布局目标。
    target: SplitterTarget,
}

/// 当前进行中的 splitter 拖动。
///
/// 适用场景：Mouse Down 到 Mouse Up。示例：column splitter 保存上次 x。
#[derive(Debug, Clone)]
struct SplitterDrag {
    /// splitter 对应的布局目标。
    target: SplitterTarget,
    /// 上一次鼠标字符坐标，column 使用 x、row 使用 y。
    last_position: u16,
}

/// 终端输出源及最后一份可绘制快照。
///
/// 适用场景：每个可见 pane 独立做行级更新。示例：Patch -> 只替换对应 rows。
struct PaneCache {
    /// 用于识别 stop/restart 后替换的 PTY host。
    host_id: u64,
    /// PTY 只读输出源。
    source: TerminalTuiOutputSource,
    /// 输出变化 -> 事件的通知任务；cache 移除时停止。
    _output_watch: Option<TerminalTuiOutputWatch>,
    /// emulator damage 消费状态。
    output_state: TerminalTuiOutputState,
    /// 当前可绘制 viewport。
    frame: TerminalTuiFrame,
    /// 最近同步给 PTY 的 cols/lines。
    grid_size: (u16, u16),
    /// 普通 terminal 模式下距底部的本地 scrollback 行数。
    scroll_offset: usize,
}

/// 当前鼠标悬停的 Agent 输出 token。
///
/// 适用场景：绘制 GUI 同款链接下划线。示例：pane 第 4 行路径列 8..20。
#[derive(Debug, Clone, PartialEq, Eq)]
struct AgentOutputHover {
    /// token 所属 Agent。
    target: AgentTarget,
    /// pane terminal viewport 内行号。
    row: usize,
    /// token 起始字符列。
    start_column: usize,
    /// token 结束字符列。
    end_column: usize,
}

/// 当前 workspace terminal 的差量渲染缓存。
///
/// 适用场景：切换 workspace 或 PTY 重启时替换 source。示例：workspace 1 -> workspace 2。
struct WorkspaceTerminalCache {
    /// cache 所属 workspace。
    workspace_index: usize,
    /// 用于识别重启后的 PTY。
    host_id: u64,
    /// PTY 只读输出源。
    source: TerminalTuiOutputSource,
    /// 输出变化 -> 事件的通知任务；cache 移除时停止。
    _output_watch: Option<TerminalTuiOutputWatch>,
    /// emulator damage 消费状态。
    output_state: TerminalTuiOutputState,
    /// 当前可绘制 viewport。
    frame: TerminalTuiFrame,
    /// 最近同步给 PTY 的 cols/lines。
    grid_size: (u16, u16),
    /// 普通 terminal 模式下距底部的本地 scrollback 行数。
    scroll_offset: usize,
}

/// 一条屏幕行的基础文字和覆盖绘制。
type RenderLine = termframe::Line;

/// 鼠标点击区域绑定的动作。
type HitRegion = termframe::widgets::HitRegion<HitAction>;

/// 鼠标区域动作。
///
/// 适用场景：render 产生、event loop 消费。示例：右键 workspace -> menu。
#[derive(Debug, Clone)]
enum HitAction {
    /// NMK graph navigation follows the Markdown draft guard, e.g. Step A -> Step B.
    NmkCanvas(PathBuf, gsdv_core::nmk_canvas::NmkCanvasAction),
    /// Choose the saved mode for a workspace by path. Example: F8 -> N:M:K.
    SetNmkMode(PathBuf, crate::workspace::nmk_model::WorkspaceMode),
    /// Return from the native node terminal to its graph. Example: click F7 in the footer.
    CloseNmkTerminal,
    /// Re-read the active workspace's outline, workflow, document, charts and panels.
    RefreshFiles,
    /// Open the workspace's NMK overview Live Panel, kept up to date while visible.
    OpenNmkOverview(PathBuf),
    /// 选择 workspace。
    SelectWorkspace(usize),
    /// 选择 Agent pane/tab。
    SelectAgent {
        /// 目标 Agent。
        target: AgentTarget,
        /// 行索引。
        row_index: usize,
        /// 列索引。
        column_index: usize,
    },
    /// 打开 workspace 菜单。
    WorkspaceMenu(usize),
    /// 打开 Agent 菜单。
    AgentMenu(AgentMenuContext),
    /// 打开 pane 结构菜单。
    PaneMenu(PaneMenuContext),
    /// 展开折叠的 Agent row。
    ExpandAgentRow {
        /// workspace 索引。
        workspace_index: usize,
        /// row 索引。
        row_index: usize,
    },
    /// 展开折叠的 Agent column。
    ExpandAgentColumn {
        /// workspace 索引。
        workspace_index: usize,
        /// row 索引。
        row_index: usize,
        /// column 索引。
        column_index: usize,
    },
    /// 切换专注模式。
    ToggleSpotlight,
    /// 切换专注等级模式。
    ToggleSpotlightRankMode,
    /// 折叠或展开 workspace rail。
    ToggleSidebar,
    /// Open the workspace directory picker.
    NewWorkspace,
    /// Open the selected path as a workspace, subject to the current draft guard.
    UseWorkspaceDirectory(PathBuf),
    /// Show actions for a folder row or the blank part of its contents column.
    DirectoryActions {
        /// Outline column that contains the folder.
        depth: usize,
        /// Workspace-relative, home-relative or absolute directory key.
        key: PathBuf,
    },
    /// 打开番茄菜单。
    PomodoroMenu,
    /// 打开全局设置表单。
    OpenSettings,
    /// 打开只读 Workflow 浏览器。
    OpenWorkflow,
    /// 打开 Finder 风格目录浏览器。
    OpenDirectory,
    /// 打开当前 workspace terminal。
    OpenWorkspaceTerminal,
    /// 打开当前 workspace Helix。
    OpenWorkspaceHelix,
    /// 返回 Agent 主视图。
    ExitAuxiliaryView,
    /// 选择 Workflow 预览目标。
    SelectWorkflow(WorkflowSelectionTarget),
    /// 打开 Workflow 节点只读菜单。
    WorkflowMenu(WorkflowMenuContext),
    /// 选择目录列中的 root 或 folder。
    SelectDirectory { depth: usize, key: PathBuf },
    /// 打开目录列中的 Markdown 文件。
    OpenDirectoryMarkdown(PathBuf),
    /// 切换指定 Markdown 工作台到预览。
    MarkdownPreview(String),
    /// 切换指定 Markdown 工作台到编辑。
    MarkdownEdit(String),
    /// 把指定 Markdown 工作台的光标移动到鼠标位置。
    MarkdownPlaceCursor {
        /// 工作台稳定 key。
        key: String,
        /// 编辑正文左上角，用于把终端坐标换算为文本坐标。
        origin_x: u16,
        /// 编辑正文左上角，用于把终端坐标换算为文本坐标。
        origin_y: u16,
    },
    /// 保存指定 Markdown 工作台。
    MarkdownSave(String),
    /// 丢弃指定 Markdown 工作台草稿。
    MarkdownDiscard(String),
    /// 离开指定 Markdown 的编辑态。
    MarkdownExit(String),
    /// 预览里的图表画布（鼠标由图表路由处理）。
    ChartArea(ChartRegion),
    /// Move in the gallery visible when the terminal hit region was painted.
    GalleryMove(uiloop::OverlayId, isize),
    /// Close the painted gallery instance.
    GalleryClose(uiloop::OverlayId),
}

/// Workflow 节点右键菜单上下文。
///
/// 适用场景：只提供 Open 与 Copy path，不暴露编辑动作。
#[derive(Debug, Clone)]
struct WorkflowMenuContext {
    /// 要在右侧预览的节点。
    target: WorkflowSelectionTarget,
    /// 节点逻辑路径。
    copy_path: String,
}

/// Agent 菜单定位上下文。
///
/// 适用场景：tab 或专注列表右键。示例：subagent tab -> 可重命名/关闭。
#[derive(Debug, Clone)]
struct AgentMenuContext {
    /// Agent 目标。
    target: AgentTarget,
    /// 可选 row 索引。
    row_index: Option<usize>,
    /// 可选 column 索引。
    column_index: Option<usize>,
    /// 可选 column id。
    column_id: Option<String>,
}

/// pane 结构菜单定位上下文。
///
/// 适用场景：pane header 空白处右键。示例：row 1 col 0 -> Add column。
#[derive(Debug, Clone)]
struct PaneMenuContext {
    /// workspace 索引。
    workspace_index: usize,
    /// row 索引。
    row_index: usize,
    /// column 索引。
    column_index: usize,
    /// column id。
    column_id: String,
}

/// 菜单项与延迟执行动作。
///
/// 适用场景：右键浮层。示例：`Stop agent -> Queue(StopAgent)`。
#[derive(Debug, Clone)]
struct MenuItem {
    /// 屏幕文字。
    label: String,
    /// 点击动作；None 表示分隔提示。
    action: Option<MenuAction>,
}

impl termframe::widgets::MenuEntry for MenuItem {
    fn label(&self) -> &str {
        &self.label
    }

    fn is_separator(&self) -> bool {
        self.action.is_none()
    }

    fn submenu(&self) -> Option<Vec<Self>> {
        match &self.action {
            Some(MenuAction::Submenu { items, .. }) => Some(items.clone()),
            _ => None,
        }
    }
}

/// 菜单选择后的动作。
///
/// 适用场景：直接投 AppEvent、打开表单或确认框。
#[derive(Debug, Clone)]
enum MenuAction {
    /// Apply a graph command to its originating workspace, e.g. assign n1 to m2.
    NmkGraph(PathBuf, crate::workspace::nmk_canvas::NmkCanvasAction),
    /// Navigate from a workspace context menu. Example: Agents -> ordinary panes.
    SetNmkMode(PathBuf, crate::workspace::nmk_model::WorkspaceMode),
    /// 直接投递业务动作。
    Queue(TuiAppAction),
    /// 打开一个表单。
    Form(FormDialog),
    /// 打开确认弹层。
    Confirm {
        message: String,
        action: TuiAppAction,
    },
    /// Open child actions under their own title, e.g. Layout -> Split column.
    Submenu {
        /// Glyph used when the entry is shown in Quick actions.
        icon: quick_icons::Icon,
        /// Entries presented in the child menu.
        items: Vec<MenuItem>,
    },
    /// 在 Workflow 浏览器打开节点。
    SelectWorkflow(WorkflowSelectionTarget),
    /// 通过终端 OSC 52 复制文本。
    CopyText(String),
}

/// 右键菜单（含父链）。
type ContextMenu = termframe::widgets::Menu<MenuItem>;

/// 表单字段。
type FormField = termframe::widgets::FormField;

/// 表单提交目标。
///
/// 适用场景：把通用字段编辑器映射回具体业务动作。
#[derive(Debug, Clone)]
enum FormSubmit {
    /// 新增 Agent 到具体位置。
    AddAgent {
        /// workspace 索引。
        index: usize,
        /// 新 Agent 布局位置。
        placement: AddAgentPlacement,
    },
    /// Create a child in the selected directory, e.g. Name -> Notes.md.
    CreateDirectoryEntry {
        /// Folder under which the child is created.
        parent: PathBuf,
        /// Picker or Dir view that opened the form.
        owner: directory_picker::Owner,
        /// File or folder to create.
        kind: directory_picker::EntryKind,
    },
    /// 修改 workspace 根目录。
    ChangeWorkspace(usize),
    /// 修改 Agent 单个字符串配置。
    AgentText {
        /// Agent 目标。
        target: AgentTarget,
        /// 字段类型。
        kind: AgentTextField,
    },
    /// Edit a node field by stable workspace and actor identity, e.g. change k3's model.
    NmkText {
        path: PathBuf,
        id: String,
        kind: AgentTextField,
    },
    /// Text applied to one column of the parent NMK settings table.
    NmkColumn(uiloop::OverlayId, nmk_settings::Column),
    /// 保存番茄钟三个持久化参数。
    PomodoroSettings,
    /// 保存全局网络代理配置。
    NetworkSettings,
    /// 新增 Workflow Project。
    WorkflowAddProject {
        /// 所属 workspace。
        index: usize,
        /// 目标 gsdv-spec 相对路径。
        spec_path: PathBuf,
    },
    /// 新增 Workflow Task。
    WorkflowAddTask {
        /// 所属 workspace。
        index: usize,
        /// 目标 gsdv-spec 相对路径。
        spec_path: PathBuf,
        /// 所属 Project key。
        project_key: String,
    },
    /// 新增 Workflow Step。
    WorkflowAddStep {
        /// 所属 workspace。
        index: usize,
        /// 所属 Task 相对路径。
        task_path: PathBuf,
    },
}

/// 新 Agent 应插入的布局位置。
///
/// 适用场景：新增 tab/row/column。示例：ExistingColumn("col-1")。
#[derive(Debug, Clone)]
enum AddAgentPlacement {
    /// 既有 column。
    ExistingColumn(String),
    /// 新 row，值为插入位置前一行。
    NewRow(usize),
    /// 既有 row 的新 column。
    NewColumn(usize),
    /// Workflow 层级 sidecar，不进入普通 row/column。
    Workflow(WorkflowAgentBinding),
}

/// Agent 文本表单的业务字段。
///
/// 适用场景：模型、目录和名称。示例：Model -> SetAgentModel。
#[derive(Debug, Clone, Copy)]
enum AgentTextField {
    /// 模型。
    Model,
    /// 模型 provider。
    ModelProvider,
    /// Agent cwd。
    WorkDir,
    /// 代码 cwd。
    HelixWorkDir,
    /// subagent 名称。
    Name,
}

/// 表单对话框。
type FormDialog = termframe::widgets::Form<FormSubmit>;

/// Opaque stack payload for TUI-only widgets. Example: a terminal form retained behind the gallery.
pub(super) struct TuiOverlay(TuiLayer);

/// TUI-native controls and their instance data.
///
/// 适用场景：菜单、表单、番茄控制和休息屏统一独占输入与绘制。
#[derive(Debug, Clone)]
enum TuiLayer {
    /// 可包含父级的右键菜单树。
    Menu(ContextMenu),
    /// 编辑表单。
    Form(FormDialog),
    /// NMK role settings and global defaults table.
    NmkSettings(Box<nmk_settings::Table>),
    /// 危险动作确认。
    Confirm(termframe::widgets::Confirm<TuiAppAction>),
    /// 快捷操作网格，保留被覆盖的表单或终端。
    Quick(quick_actions::QuickActions),
    /// Column-based directory chooser for a new workspace.
    DirectoryPicker(directory_picker::Picker),
    /// 番茄状态和操作层。
    Pomodoro,
    /// 切换 Markdown target 前的未保存确认。
    MarkdownUnsaved {
        /// 用户确认后继续执行的原点击动作。
        pending: Box<HitAction>,
        /// 原点击字符列。
        x: u16,
        /// 原点击字符行。
        y: u16,
    },
}

/// 原生 TUI 的渲染和交互状态。
///
/// 适用场景：单进程主循环。示例：idle 时不写 stdout。
struct TuiState {
    /// Keyboard and mouse focus for the workspace relationship graph and conversation.
    nmk: nmk::NmkTui,
    /// 最大输出 FPS 节拍。
    /// `--fps` 渲染上限，交给事件循环。
    fps: u16,
    /// 有 PTY 输出等待在下一帧编码。
    terminal_output_pending: bool,
    /// 终端输出通知：合并成一个待处理的 `AppEvent::TuiTerminalOutput`。
    terminal_output_notify: Option<(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
    /// 当前终端尺寸。
    size: (u16, u16),
    /// TUI 已观察到的等级模式 leader。
    spotlight_rank_leader_agent_id: Option<String>,
    /// workspace rail 是否折叠为最小宽度。
    sidebar_collapsed: bool,
    /// 可见 Busy 状态的旋转与颜色帧。
    busy_frame: usize,
    /// 上次推进 Busy 动画的时间；无可见 Busy 时为空。
    last_busy_frame_at: Option<Instant>,
    /// 上次绘制的番茄剩余分钟数，用于避免常驻 TUI 每秒输出。
    last_pomodoro_minute: Option<u64>,
    /// 当前键盘输入目标。
    focused_target: Option<AgentTarget>,
    /// 当前 Agent 输出 hover token。
    output_hover: Option<AgentOutputHover>,
    /// 每个已见 pane 的 terminal diff cache。
    panes: BTreeMap<AgentTarget, PaneCache>,
    /// 当前 workspace terminal 的差量 cache。
    workspace_terminal: Option<WorkspaceTerminalCache>,
    /// 当前 workspace Helix 的差量 cache。
    helix_terminal: Option<WorkspaceTerminalCache>,
    /// Helix terminal 是否已接收本轮主键按下，用于限定拖动和松开转发。
    helix_primary_mouse_down: bool,
    /// TUI Workflow 浏览状态。
    workflow_browser: WorkflowBrowser,
    /// TUI Column View 目录浏览状态。
    directory_browser: DirectoryBrowser,
    /// Dir 与 Workflow 共用的 Markdown 编辑工作台集合。
    markdown_workbenches: MarkdownWorkbenches,
    /// 保存成功后才允许执行的 Markdown 导航。
    pending_markdown_navigation: Option<PendingMarkdownNavigation>,
    /// 上一帧图片画廊摘要，用于已打开时的新图增量重绘。
    image_gallery_fingerprint: Option<(uiloop::OverlayId, usize, usize, usize)>,
    /// 最近一次 Workflow 数据摘要。
    workflow_fingerprint: String,
    /// 当前布局中的可见 panes。
    visible_panes: Vec<PaneLayout>,
    /// 当前布局中的 row/column 折叠恢复区。
    layout_restore_regions: Vec<LayoutRestoreRegion>,
    /// 行级差量渲染器，持有上次实际写出的 frame。
    renderer: termframe::Renderer,
    /// 跨帧复用的帧内存。
    frame: termframe::Frame,
    /// 强制下一帧输出。
    dirty: bool,
    /// 状态和布局变化摘要。
    state_fingerprint: String,
    /// 当前鼠标命中区。
    hit_regions: Vec<HitRegion>,
    /// Live Panel 视图状态（滚动、图表、命中区）。
    panel_view: PanelView,
    /// 当前 frame 的可拖动 splitter 命中区。
    splitter_regions: Vec<SplitterRegion>,
    /// 当前进行中的 splitter 拖动。
    splitter_drag: Option<SplitterDrag>,
    /// 鼠标当前悬停的 splitter，用粗线提供终端内拖动反馈。
    splitter_hover: Option<SplitterTarget>,
    /// 鼠标悬停 splitter 时的 cell 坐标，用箭头标出可拖动方向。
    splitter_hover_position: Option<(u16, u16)>,
    /// 左侧列表滚动偏移。
    sidebar_scroll: usize,
    /// 当前聚焦 Agent 的宿主终端光标位置。
    cursor_position: Option<(u16, u16)>,
    /// 下一帧写入客户端剪贴板的文本。
    pending_clipboard_text: Option<String>,
    /// Shift 原生选择的按住或锁存状态。
    native_selection: NativeSelectionState,
}

impl TuiState {
    /// 创建 TUI 状态。
    ///
    /// 适用场景：进入 alternate screen 后。示例：fps=4 -> 250ms 闸门。
    fn new(fps: u16, size: (u16, u16), capabilities: termframe::Capabilities) -> Self {
        Self {
            fps,
            nmk: Default::default(),
            terminal_output_pending: false,
            terminal_output_notify: None,
            size,
            spotlight_rank_leader_agent_id: None,
            sidebar_collapsed: false,
            busy_frame: 0,
            last_busy_frame_at: None,
            last_pomodoro_minute: None,
            focused_target: None,
            output_hover: None,
            panes: BTreeMap::new(),
            workspace_terminal: None,
            helix_terminal: None,
            helix_primary_mouse_down: false,
            workflow_browser: WorkflowBrowser::default(),
            directory_browser: DirectoryBrowser::default(),
            markdown_workbenches: MarkdownWorkbenches::default(),
            pending_markdown_navigation: None,
            image_gallery_fingerprint: None,
            workflow_fingerprint: String::new(),
            visible_panes: Vec::new(),
            layout_restore_regions: Vec::new(),
            renderer: termframe::Renderer::new(termframe::DiffOptions {
                scroll_regions: capabilities.scroll_regions,
                synchronized: capabilities.synchronized_output,
            }),
            frame: termframe::Frame::default(),
            dirty: true,
            state_fingerprint: String::new(),
            hit_regions: Vec::new(),
            panel_view: PanelView::default(),
            splitter_regions: Vec::new(),
            splitter_drag: None,
            splitter_hover: None,
            splitter_hover_position: None,
            sidebar_scroll: 0,
            cursor_position: None,
            pending_clipboard_text: None,
            native_selection: NativeSelectionState::Inactive,
        }
    }

    /// 运行 TUI：事件循环由 uiloop 接管。
    ///
    /// - 终端输入由独立线程监听并投递 `AppEvent::TuiInput`，和后台事件走同一个队列；
    ///   任何事件到达都立即唤醒循环，没有空闲轮询。
    /// - 每批：`batch_start` 到期检查 -> 消费事件 -> `batch_end` 同步派生状态、决定是否渲染、
    ///   安排下一个截止时间。
    /// - 渲染受 `--fps` 上限约束；PTY damage 只在真正出帧时编码。
    ///
    /// 适用场景：TUI 生命周期。示例：Ctrl+Q -> Ok。
    fn run(
        &mut self,
        stdout: &mut Stdout,
        app: &mut WorkspaceApp,
        ctx: &FrontendWake,
    ) -> Result<()> {
        let mut event_loop = app
            .event_loop
            .take()
            .context("TUI event loop already running")?;
        event_loop.set_config(uiloop::Config {
            event_budget: TUI_EVENT_BUDGET,
            max_frame_rate: u32::from(self.fps),
        });
        uiloop::crossterm::spawn_input(event_loop.sender(), |input| {
            Some(AppEvent::TuiInput(input))
        })
        .context("failed to spawn TUI input listener")?;
        self.terminal_output_notify = Some((
            app.ctl.workspace.background_runtime.handle().clone(),
            event_loop
                .sender()
                .coalescer(|| AppEvent::TuiTerminalOutput),
        ));
        // 首批立即运行：同步布局、启动可见 Agent，并画出第一帧。
        event_loop.wake_at(Instant::now());
        event_loop.mark_render_dirty();
        let mut driver = TuiLoop {
            tui: self,
            app,
            ctx,
            stdout,
            error: None,
        };
        event_loop.run(&mut driver);
        let error = driver.error.take();
        app.event_loop = Some(event_loop);
        error.map_or(Ok(()), Err)
    }

    /// 为可见 terminal 输出源挂上"有新输出 -> 事件"的通知（循环未启动时不挂）。
    fn watch_terminal_output(
        &self,
        source: &TerminalTuiOutputSource,
    ) -> Option<TerminalTuiOutputWatch> {
        let (runtime, notify) = self.terminal_output_notify.as_ref()?;
        let notify = notify.clone();
        Some(source.watch_changes(runtime, move || {
            notify.trigger();
        }))
    }

    /// Busy 动画下一帧的时间；没有可见 Busy 时为空。
    fn next_busy_animation_delay(&self, app: &WorkspaceApp) -> Option<Duration> {
        if !self.has_visible_busy_agent(app) {
            return None;
        }
        Some(self.last_busy_frame_at.map_or(Duration::ZERO, |last| {
            TUI_BUSY_ANIMATION_INTERVAL.saturating_sub(last.elapsed())
        }))
    }

    /// 番茄倒计时可见时，按秒检查剩余分钟是否变化。
    fn next_pomodoro_countdown_delay(&self, app: &WorkspaceApp) -> Option<Duration> {
        let visible = app.tui_page() == Page::Agents
            || matches!(app.tui_layer(), Some(TuiLayer::Pomodoro))
            || matches!(app.ctl.top_input_layer(), Some((_, LayerKind::Pomodoro)));
        (visible && self.last_pomodoro_minute.is_some()).then_some(Duration::from_secs(1))
    }

    /// 等级模式只在最高优先级停止 Agent 变化时切换 TUI 目标。
    ///
    /// 适用场景：专注模式后台状态变化。示例：全部活跃 -> 保持当前 Agent。
    fn sync_spotlight_rank_target(&mut self, app: &WorkspaceApp) {
        if app.tui_page() != Page::Agents
            || !app.ctl.router.current().spotlight
            || !app.ctl.spotlight_rank_mode
        {
            self.spotlight_rank_leader_agent_id = None;
            return;
        }
        let leader = app.ctl.spotlight_agents().into_iter().find(|entry| {
            entry.manually_stopped
                || matches!(
                    entry.activity,
                    WorkspaceActivity::Idle | WorkspaceActivity::Error
                )
        });
        let Some(leader) = leader else {
            // 全部 Agent 活跃时不能抢走用户正在查看的目标。
            self.spotlight_rank_leader_agent_id = None;
            return;
        };
        if self.spotlight_rank_leader_agent_id.as_deref() == Some(&leader.agent_id) {
            return;
        }
        self.spotlight_rank_leader_agent_id = Some(leader.agent_id);
        self.focused_target = Some(AgentTarget {
            workspace_index: leader.workspace_index,
            slot: leader.slot,
        });
        self.dirty = true;
    }

    /// 根据现有 workspace row/col 或专注列表生成 pane，并只启动可见 Agent。
    ///
    /// 适用场景：每轮轻量同步。示例：切 tab -> 新 target 建 source。
    fn sync_layout_and_terminals(&mut self, app: &mut WorkspaceApp, ctx: &FrontendWake) {
        if app.tui_nmk_active() {
            // The graph owns its conversations. Remove old pane hit targets before an idle
            // tick can recreate an Agent terminal or deliver keystrokes to a hidden pane.
            if !self.visible_panes.is_empty() || !self.layout_restore_regions.is_empty() {
                self.visible_panes.clear();
                self.layout_restore_regions.clear();
                self.dirty = true;
            }
            return;
        }
        if app.tui_page() != Page::Agents && !self.layout_restore_regions.is_empty() {
            self.layout_restore_regions.clear();
            self.dirty = true;
        }
        match app.tui_page() {
            Page::Workflow => {
                let index = app.ctl.active_workspace();
                let should_load = app
                    .ctl
                    .workspace
                    .slots
                    .get(index)
                    .map(|slot| &slot.workflow)
                    .is_some_and(|state| {
                        state.tree.is_none() && !state.loading && state.load_error.is_none()
                    });
                if should_load {
                    app.ctl.request_workflow_tree_refresh(index);
                }
                let state = app
                    .ctl
                    .workspace
                    .slots
                    .get(index)
                    .map(|slot| &slot.workflow);
                sync_browser(
                    &mut self.workflow_browser,
                    app.ctl.active_workspace_id(),
                    state.and_then(|state| state.tree.as_ref()),
                );
                if let Some(selected) = state.and_then(|state| state.selected.clone()) {
                    self.workflow_browser.selected = Some(selected);
                }
                let workflow_agent = state
                    .and_then(|state| {
                        let tree = state.tree.as_ref()?;
                        let selected = self.workflow_browser.selected.as_ref()?;
                        let binding =
                            crate::workspace::workflow::workflow_agent_binding(tree, selected)?;
                        (state.active_agent_target.as_ref() == Some(&binding.target))
                            .then_some(binding.target)
                    })
                    .and_then(|target| {
                        app.ctl
                            .workspace
                            .slots
                            .get(index)
                            .map(|slot| &slot.data)?
                            .subagents
                            .iter()
                            .find_map(|agent| {
                                (agent.workflow_target.as_ref() == Some(&target))
                                    .then_some(agent.id.clone())
                            })
                    });
                let next = workflow_agent
                    .map(|id| {
                        vec![PaneLayout {
                            rect: column_browser::workflow_workbench_rect(self.size),
                            target: AgentTarget {
                                workspace_index: index,
                                slot: AgentSlotId::Subagent(id),
                            },
                            row_index: 0,
                            column_index: 0,
                            column_id: "workflow-agent".to_string(),
                            tabs: Vec::new(),
                        }]
                    })
                    .unwrap_or_default();
                if pane_layout_fingerprint(&next) != pane_layout_fingerprint(&self.visible_panes) {
                    self.visible_panes = next;
                    self.dirty = true;
                }
                let fingerprint = workflow::state_fingerprint(state);
                self.focused_target = self.visible_panes.first().map(|pane| pane.target.clone());
                self.sync_visible_agent_terminals(app, ctx);
                if fingerprint != self.workflow_fingerprint {
                    self.workflow_fingerprint = fingerprint;
                    self.dirty = true;
                }
                return;
            }
            Page::Directory => {
                if !self.visible_panes.is_empty() {
                    self.visible_panes.clear();
                    self.dirty = true;
                }
                return;
            }
            Page::Terminal => {
                if !self.visible_panes.is_empty() {
                    self.visible_panes.clear();
                    self.dirty = true;
                }
                self.sync_workspace_terminal(app, ctx);
                return;
            }
            Page::Helix => {
                if !self.visible_panes.is_empty() {
                    self.visible_panes.clear();
                    self.dirty = true;
                }
                self.sync_helix_terminal(app);
                return;
            }
            Page::Agents => {}
        }
        let next = self.compute_pane_layout(app);
        if pane_layout_fingerprint(&next.panes) != pane_layout_fingerprint(&self.visible_panes)
            || next.restore_regions != self.layout_restore_regions
        {
            self.visible_panes = next.panes;
            self.layout_restore_regions = next.restore_regions;
            self.dirty = true;
        }
        if self
            .focused_target
            .as_ref()
            .is_none_or(|target| !self.visible_panes.iter().any(|pane| &pane.target == target))
        {
            self.focused_target = self.visible_panes.first().map(|pane| pane.target.clone());
        }

        self.sync_visible_agent_terminals(app, ctx);
    }

    /// 同步当前可见 Agent pane 的 host、尺寸与远程输出缓存。
    ///
    /// 适用场景：普通 Agent 网格与 Workflow 工作台共用。例：切换目标 -> 创建对应缓存。
    fn sync_visible_agent_terminals(&mut self, app: &mut WorkspaceApp, ctx: &FrontendWake) {
        for pane in &self.visible_panes {
            app.ctl
                .ensure_agent_terminal_host(pane.target.workspace_index, &pane.target.slot);
            let body = pane_body_rect(pane);
            let terminal_lines = body.height.max(1);
            let terminal_cols = body.width.max(1);
            let Some(host) = app
                .ctl
                .workspace
                .slots
                .get_mut(pane.target.workspace_index)
                .map(|slot| &mut slot.terminals)
                .and_then(|hosts| hosts.agents.get_mut(&pane.target.slot))
                .and_then(|slot| slot.host.as_mut())
            else {
                continue;
            };
            let grid_size = (terminal_cols, terminal_lines);
            let host_id = host.id();
            if self
                .panes
                .get(&pane.target)
                .is_some_and(|cache| cache.host_id != host_id)
            {
                self.panes.remove(&pane.target);
            }
            if self
                .panes
                .get(&pane.target)
                .is_none_or(|cache| cache.grid_size != grid_size)
            {
                host.resize_remote_grid(terminal_cols, terminal_lines);
            }
            if !self.panes.contains_key(&pane.target) {
                let source = host.tui_output_source();
                let output_watch = self.watch_terminal_output(&source);
                let (frame, output_state) = source.frame(0);
                self.panes.insert(
                    pane.target.clone(),
                    PaneCache {
                        host_id,
                        source,
                        _output_watch: output_watch,
                        output_state,
                        frame,
                        grid_size,
                        scroll_offset: 0,
                    },
                );
                self.dirty = true;
            } else if let Some(cache) = self.panes.get_mut(&pane.target) {
                cache.grid_size = grid_size;
            }
        }
    }

    /// 判断 pane 是否是 workspace 记录的唯一输入焦点。
    ///
    /// 适用场景：同一 Agent 可出现在多个 pane，不能用 AgentTarget 猜焦点。示例：重复 target -> 仅 row/column 匹配项为 true。
    fn pane_is_focused(&self, app: &WorkspaceApp, pane: &PaneLayout) -> bool {
        if app.ctl.router.current().spotlight || app.tui_page() == Page::Workflow {
            return self.focused_target.as_ref() == Some(&pane.target);
        }
        app.ctl
            .workspace
            .slots
            .get(pane.target.workspace_index)
            .map(|slot| &slot.data)
            .and_then(|workspace| workspace.agent_focus)
            .is_some_and(|focus| {
                focus.row_index == pane.row_index && focus.column_index == pane.column_index
            })
    }

    /// 返回当前 focused pane 的边界色，Busy 时随状态帧交替。
    ///
    /// 适用场景：顶部、外沿和共享 splitter 必须同步闪烁。示例：Busy -> 绿/青交替，Idle -> 青色。
    fn focused_pane_border_color(&self, app: &WorkspaceApp) -> (u8, u8, u8) {
        let busy = self
            .visible_panes
            .iter()
            .find(|pane| self.pane_is_focused(app, pane))
            .is_some_and(|pane| {
                app.ctl
                    .agent_slot_activity(pane.target.workspace_index, &pane.target.slot)
                    == WorkspaceActivity::Busy
            });
        if busy {
            busy_animation_color(self.busy_frame)
        } else {
            (34, 211, 238)
        }
    }

    /// 从共享 Document/Workflow 状态同步 TUI Markdown 草稿基线。
    ///
    /// 适用场景：异步加载、保存或 watcher 刷新到达。示例：保存成功 -> dirty 清除。
    fn sync_markdown_workbenches(&mut self, app: &WorkspaceApp) {
        let changed = match app.tui_page() {
            Page::Agents if app.tui_nmk_active() => {
                let ws = &app.ctl.workspace.slots[app.ctl.active_workspace()].data;
                app.ctl
                    .workspace
                    .nmk_view(&ws.path)
                    .and_then(|view| view.previewed_step()?.markdown_target())
                    .is_some_and(|target| {
                        column_browser::sync_step_workbench(
                            "nmk-step",
                            &target,
                            app.ctl
                                .workspace
                                .slots
                                .get(app.ctl.active_workspace())
                                .map(|slot| &slot.workflow),
                            &mut self.markdown_workbenches,
                            true,
                            &ws.path,
                        )
                    })
            }
            Page::Workflow => column_browser::sync_workflow_workbenches(
                &self.workflow_browser,
                app.ctl
                    .workspace
                    .slots
                    .get(app.ctl.active_workspace())
                    .map(|slot| &slot.workflow),
                &mut self.markdown_workbenches,
                true,
                app.ctl
                    .workspace
                    .slots
                    .get(app.ctl.active_workspace())
                    .map(|slot| &slot.data)
                    .map(|workspace| workspace.path.as_path())
                    .unwrap_or_else(|| Path::new(".")),
            ),
            Page::Directory => column_browser::sync_directory_workbench(
                &self.directory_browser,
                app.ctl
                    .workspace
                    .slots
                    .get(app.ctl.active_workspace())
                    .map(|slot| &slot.document),
                &mut self.markdown_workbenches,
            ),
            Page::Agents | Page::Terminal | Page::Helix => false,
        };
        if changed {
            self.dirty = true;
        }
    }

    /// 同步预览中的 ```chart 块，并把新块派发到后台解析 + prepare。
    ///
    /// 适用场景：预览首次出现或文本变化。示例：新 chart 块 -> 后台构建 -> `TuiChartBuilt`。
    fn request_markdown_charts(&mut self, app: &WorkspaceApp) {
        let mut changed = false;
        let mut requests = Vec::new();
        let mut diagram_requests = Vec::new();
        for (key, item) in &mut self.markdown_workbenches.items {
            if item.mode != MarkdownWorkbenchMode::Preview {
                continue;
            }
            if item.charts.sync(&item.editor.text) {
                changed = true;
                let charts = &item.charts;
                app.chart_deps.retain(
                    &chart_deps::ChartDepOwner::Tui {
                        workbench: key.clone(),
                    },
                    |id| charts.contains(id),
                );
            }
            // 只比较路径（不做 IO）；规范化与越界检查在后台解析时做。
            let origin = crate::workspace::chart_block::chart_origin(
                item.markdown_file.as_deref(),
                app.ctl
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .map(|workspace| workspace.path.as_path()),
            );
            for request in item.charts.diagrams.take_requests() {
                diagram_requests.push((key.clone(), request, origin.clone()));
            }
            let requested = item.charts.take_build_requests();
            if requested.is_empty() {
                continue;
            }
            for request in requested {
                requests.push((key.clone(), request, origin.clone()));
            }
        }
        let items = &self.markdown_workbenches.items;
        let panel = &self.panel_view;
        // 焦点也可能在 Live Panel md 块的图上（同一套焦点路由）：按面板的块判断是否还在。
        self.markdown_workbenches.chart_pointer.retain(|key, id| {
            if key.starts_with(PANEL_CHART_PREFIX) {
                return panel.has_markdown_block(key, id);
            }
            items.get(key).is_some_and(|item| item.charts.contains(id))
        });
        if changed {
            self.dirty = true;
        }
        diagram::spawn_diagram_builds(app, diagram_requests);
        if requests.is_empty() {
            return;
        }
        let background = {
            let (r, g, b) = tui_markdown_palette().background;
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        for (workbench, request, origin) in requests {
            let tx = app.app_event_tx.clone();
            let background = background.clone();
            let id = request.id;
            gsdv_core::task::spawn_on(&app.ctl.workspace.background_runtime, async move {
                let (result, meta) = gsdv_core::task::spawn_blocking(move || {
                    request.build(origin.as_ref(), &background)
                })
                .await
                .unwrap_or_else(|error| (Err(error.to_string()), Default::default()));
                let _ = tx.send(AppEvent::TuiChartBuilt(TuiChartBuilt {
                    workbench,
                    id,
                    result,
                    meta,
                }));
            });
        }
    }

    /// 装入后台构建好的图表（AppEvent drain 内调用，只改内存状态）。
    fn apply_chart_built(&mut self, built: TuiChartBuilt, watch: &chart_deps::ChartDeps) {
        let TuiChartBuilt {
            workbench,
            id,
            result,
            meta,
        } = built;
        if workbench.starts_with(PANEL_CHART_PREFIX) {
            self.panel_view
                .apply_built(&workbench, id, result, Instant::now());
            self.dirty = true;
            return;
        }
        if let Some(item) = self.markdown_workbenches.items.get_mut(&workbench)
            && item.charts.apply_built_meta(id, result, &meta)
        {
            self.dirty = true;
            watch.track(chart_deps::ChartDepOwner::Tui { workbench }, id, meta.deps);
        }
    }

    /// 装入后台排好的 mermaid 图，并登记 `file=` 读过的文件（改动后经 `ChartFilesChanged` 重建）。
    fn apply_diagram_built(&mut self, built: TuiDiagramBuilt, watch: &chart_deps::ChartDeps) {
        let TuiDiagramBuilt {
            workbench,
            id,
            result,
            deps,
        } = built;
        if workbench.starts_with(PANEL_CHART_PREFIX) {
            self.dirty |= self.panel_view.apply_diagram_built(&workbench, id, result);
            return;
        }
        if let Some(item) = self.markdown_workbenches.items.get_mut(&workbench)
            && item.charts.apply_diagram_built(id, result)
        {
            self.dirty = true;
            watch.track(chart_deps::ChartDepOwner::Tui { workbench }, id, deps);
        }
    }

    /// 块引用的外部文件变了：重新派发构建（`batch_end` 取请求），已不存在的块取消观察。
    fn apply_chart_files_changed(
        &mut self,
        workbench: String,
        ids: Vec<u64>,
        watch: &chart_deps::ChartDeps,
    ) {
        let owner = chart_deps::ChartDepOwner::Tui {
            workbench: workbench.clone(),
        };
        let item = self.markdown_workbenches.items.get_mut(&workbench);
        let mut item = item;
        for id in ids {
            let alive = item
                .as_mut()
                .is_some_and(|item| item.charts.files_changed(id));
            if alive {
                self.dirty = true;
            } else {
                watch.forget(&owner, id);
            }
        }
    }

    /// 可见图表停在动画中间帧时再出一帧。
    fn refresh_chart_animation(&mut self) {
        let now = Instant::now();
        for item in self.markdown_workbenches.items.values_mut() {
            if item.charts.start_visible_enters(now) {
                self.dirty = true;
            }
        }
        // 面板 md 块里的 ```chart 同样等到第一次出现在屏幕上再播 enter 动画。
        if self.panel_view.start_visible_enters(now) || self.panel_view.animating() {
            self.dirty = true;
        }
        if self
            .markdown_workbenches
            .items
            .values()
            .any(|item| item.charts.animating())
        {
            self.dirty = true;
        }
    }

    /// 可见图表里最早的动画帧时间。
    fn next_chart_frame(&self) -> Option<Instant> {
        let now = Instant::now();
        self.markdown_workbenches
            .items
            .values()
            .filter_map(|item| item.charts.next_frame(now))
            .min()
    }

    /// 执行路由给图表的命令，返回图表是否产生了动作（mermaid 块：视图是否变了）。
    fn apply_chart_commands(&mut self, commands: Vec<ChartCommand>) -> bool {
        let mut reacted = false;
        for command in commands {
            match command {
                // 预览与 Live Panel md 块共用：按 key 找块（面板块的离开、悬停也要送到）。
                ChartCommand::Input { key, id, input } => {
                    if let Some(charts) = self.fenced_blocks_mut(&key) {
                        let (acted, changed) = charts.handle_input(id, input);
                        reacted |= acted;
                        self.dirty |= changed;
                    }
                }
                ChartCommand::CancelBrush { key, id } => {
                    if let Some(charts) = self.fenced_blocks_mut(&key) {
                        self.dirty |= charts.apply_action(id, termchart::Action::Brush(None));
                    }
                }
                ChartCommand::Diagram { key, id, input } => {
                    if let Some(charts) = self.fenced_blocks_mut(&key) {
                        let changed = charts.handle_diagram(id, input);
                        reacted |= changed;
                        self.dirty |= changed;
                    }
                }
            }
        }
        reacted
    }

    /// 工作台 key 对应的围栏块状态：预览工作台，或 Live Panel 的 md 块（key 以 `PANEL_CHART_PREFIX` 开头）。
    ///
    /// 示例：`"/ws/a.md"` -> 预览的 `ChartBlocks`；`"panel\u{1f}…"` -> 面板 md 块的。
    fn fenced_blocks_mut(&mut self, key: &str) -> Option<&mut chart::ChartBlocks> {
        if key.starts_with(PANEL_CHART_PREFIX) {
            return self.panel_view.markdown_charts_mut(key);
        }
        self.markdown_workbenches
            .items
            .get_mut(key)
            .map(|item| &mut item.charts)
    }

    /// 这个块是不是图块（mermaid / g6：焦点路由按它选浏览映射，其余照图表规则）。
    fn is_diagram_block(&mut self, key: &str, id: u64) -> bool {
        self.fenced_blocks_mut(key)
            .is_some_and(|charts| charts.is_diagram(id))
    }

    /// 这个块是不是 g6 图（焦点路由另外交给它图操作键）。
    fn is_graph_block(&mut self, key: &str, id: u64) -> bool {
        self.fenced_blocks_mut(key)
            .is_some_and(|charts| charts.is_graph(id))
    }

    /// 预览（与 Live Panel md 块）里的图表鼠标路由；返回事件是否已被图表消费。
    ///
    /// 适用场景：悬停 tooltip、图例点击、焦点图表的滚轮缩放、mermaid 块的拖动 / 焦点滚轮浏览。
    /// 示例：普通滚轮 -> 继续滚动预览。
    fn route_chart_mouse(&mut self, event: &MouseEvent) -> bool {
        let hit = chart_region_at(&self.hit_regions, event.column, event.row);
        let focused_before = self.markdown_workbenches.chart_pointer.focused.clone();
        let hovered_before = self.markdown_workbenches.chart_pointer.hovered.clone();
        // 拖动中按拖动的块，否则按指针下的块，决定走 mermaid 浏览映射还是图表映射。
        let target = self
            .markdown_workbenches
            .chart_pointer
            .dragging
            .as_ref()
            .map(|(region, _, _)| (region.key.clone(), region.id))
            .or_else(|| hit.as_ref().map(|region| (region.key.clone(), region.id)));
        let diagram = target.is_some_and(|(key, id)| self.is_diagram_block(&key, id));
        let pointer = &mut self.markdown_workbenches.chart_pointer;
        let route = if diagram {
            pointer.route_diagram(event, hit)
        } else {
            pointer.route(event, hit)
        };
        // 焦点或悬停的块变了：重画（键盘模式徽标随它们出现 / 变化）。
        let pointer = &self.markdown_workbenches.chart_pointer;
        if pointer.focused != focused_before || pointer.hovered != hovered_before {
            self.dirty = true;
        }
        match route {
            ChartRoute::PassThrough(commands) => {
                self.apply_chart_commands(commands);
                false
            }
            ChartRoute::Consumed(commands) => {
                self.apply_chart_commands(commands);
                true
            }
            ChartRoute::Wheel(command) => self.apply_chart_commands(vec![command]),
        }
    }

    /// 焦点图表的键盘输入；返回是否已消费。
    fn route_chart_key(&mut self, key: &KeyEvent) -> bool {
        let focused_before = self.markdown_workbenches.chart_pointer.focused.clone();
        let diagram = focused_before
            .clone()
            .is_some_and(|(workbench, id)| self.is_diagram_block(&workbench, id));
        let graph = focused_before
            .clone()
            .is_some_and(|(workbench, id)| self.is_graph_block(&workbench, id));
        let pointer = &mut self.markdown_workbenches.chart_pointer;
        let command = if diagram {
            pointer.route_diagram_key(key, graph)
        } else {
            pointer.route_key(key)
        };
        let Some(command) = command else {
            return false;
        };
        if self.markdown_workbenches.chart_pointer.focused != focused_before {
            self.dirty = true;
        }
        self.apply_chart_commands(vec![command]);
        true
    }

    /// 为当前 TUI Markdown 草稿派发去重后的本地图片加载。
    ///
    /// 适用场景：预览首次出现或编辑新增图片引用。示例：新 `a.png` -> 后台 decode。
    fn request_markdown_images(&self, app: &mut WorkspaceApp) {
        let paths = self
            .markdown_workbenches
            .items
            .values()
            .flat_map(|item| item.image_paths.iter().cloned())
            .collect::<BTreeSet<_>>();
        for path in paths {
            app.ctl.request_local_image(path, false);
        }
    }

    /// 创建或同步当前 workspace terminal 的输出 cache 与字符尺寸。
    ///
    /// 适用场景：进入 Terminal、resize 或切换 workspace。示例：120x40 -> PTY 120x39。
    fn sync_workspace_terminal(&mut self, app: &mut WorkspaceApp, ctx: &FrontendWake) {
        let index = app.ctl.active_workspace();
        app.ctl
            .spawn_terminal_host_for_workspace(index, TerminalSurfaceKind::Workspace);
        let terminal_cols = self.size.0.max(1);
        let terminal_lines = self.size.1.saturating_sub(1).max(1);
        let Some(host) = app
            .ctl
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
            .and_then(|hosts| hosts.workspace.as_mut())
        else {
            return;
        };
        let host_id = host.id();
        let grid_size = (terminal_cols, terminal_lines);
        let replace = self
            .workspace_terminal
            .as_ref()
            .is_none_or(|cache| cache.workspace_index != index || cache.host_id != host_id);
        if replace {
            let source = host.tui_output_source();
            let output_watch = self.watch_terminal_output(&source);
            let (frame, output_state) = source.frame(0);
            self.workspace_terminal = Some(WorkspaceTerminalCache {
                workspace_index: index,
                host_id,
                source,
                _output_watch: output_watch,
                output_state,
                frame,
                grid_size,
                scroll_offset: 0,
            });
            host.resize_remote_grid(terminal_cols, terminal_lines);
            self.dirty = true;
            return;
        }
        if let Some(cache) = self.workspace_terminal.as_mut()
            && cache.grid_size != grid_size
        {
            host.resize_remote_grid(terminal_cols, terminal_lines);
            cache.grid_size = grid_size;
            self.dirty = true;
        }
    }

    /// 创建或同步当前 workspace Helix 的输出 cache 与字符尺寸。
    ///
    /// 适用场景：底栏打开 Helix 或文件点击完成。示例：120x40 -> Helix 120x39。
    fn sync_helix_terminal(&mut self, app: &mut WorkspaceApp) {
        let index = app.ctl.active_workspace();
        let terminal_cols = self.size.0.max(1);
        let terminal_lines = self.size.1.saturating_sub(1).max(1);
        let Some(host) = app
            .ctl
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
            .and_then(|hosts| hosts.helix.as_mut())
        else {
            return;
        };
        let host_id = host.id();
        let grid_size = (terminal_cols, terminal_lines);
        let replace = self
            .helix_terminal
            .as_ref()
            .is_none_or(|cache| cache.workspace_index != index || cache.host_id != host_id);
        if replace {
            let source = host.tui_output_source();
            let output_watch = self.watch_terminal_output(&source);
            let (frame, output_state) = source.frame(0);
            self.helix_terminal = Some(WorkspaceTerminalCache {
                workspace_index: index,
                host_id,
                source,
                _output_watch: output_watch,
                output_state,
                frame,
                grid_size,
                scroll_offset: 0,
            });
            host.resize_remote_grid(terminal_cols, terminal_lines);
            self.dirty = true;
            return;
        }
        if let Some(cache) = self.helix_terminal.as_mut()
            && cache.grid_size != grid_size
        {
            host.resize_remote_grid(terminal_cols, terminal_lines);
            cache.grid_size = grid_size;
            self.dirty = true;
        }
    }

    /// 计算当前模式的可见 pane 字符矩形。
    ///
    /// 适用场景：resize、workspace 布局变化。示例：两列 -> 各占可用宽度一半。
    fn compute_pane_layout(&self, app: &WorkspaceApp) -> AgentPaneLayout {
        let (width, height) = self.size;
        if width < TUI_MIN_WIDTH || height < TUI_MIN_HEIGHT {
            return AgentPaneLayout::default();
        }
        let sidebar = sidebar_width(width, self.sidebar_collapsed);
        let sidebar_separator = u16::from(sidebar > 0);
        let body = TuiRect {
            x: sidebar.saturating_add(sidebar_separator),
            y: 0,
            width: width.saturating_sub(sidebar.saturating_add(sidebar_separator)),
            height: height.saturating_sub(1),
        };
        // Live Panel 右 / 下分屏时让出面板区域。
        let body = self.panel_split_body(app, body);
        if app.ctl.router.current().spotlight {
            let spotlight_agents = app.ctl.spotlight_agents();
            let target = self
                .focused_target
                .clone()
                .filter(|target| {
                    spotlight_agents.iter().any(|entry| {
                        entry.workspace_index == target.workspace_index && entry.slot == target.slot
                    })
                })
                .or_else(|| {
                    spotlight_agents.first().map(|entry| AgentTarget {
                        workspace_index: entry.workspace_index,
                        slot: entry.slot.clone(),
                    })
                });
            return AgentPaneLayout {
                panes: target
                    .map(|target| PaneLayout {
                        rect: body,
                        target,
                        row_index: 0,
                        column_index: 0,
                        column_id: "spotlight".to_string(),
                        tabs: Vec::new(),
                    })
                    .into_iter()
                    .collect(),
                restore_regions: Vec::new(),
            };
        }
        let Some(workspace) = app
            .ctl
            .workspace
            .slots
            .get(app.ctl.active_workspace())
            .map(|slot| &slot.data)
        else {
            return AgentPaneLayout::default();
        };
        let mut grid = termframe::widgets::GridLayout::default();
        termframe::widgets::grid::layout(
            &workspace.agent_rows,
            body,
            termframe::widgets::GridMetrics {
                splitter: TUI_SPLITTER_SIZE,
                collapsed_row: TUI_COLLAPSED_ROW_HEIGHT,
                collapsed_column: TUI_COLLAPSED_COLUMN_WIDTH,
            },
            &mut grid,
        );
        let workspace_index = app.ctl.active_workspace();
        let panes = grid
            .panes
            .iter()
            .filter_map(|pane| {
                let column = workspace
                    .agent_rows
                    .get(pane.pos.row)?
                    .columns
                    .get(pane.pos.column)?;
                Some(PaneLayout {
                    rect: pane.rect,
                    target: AgentTarget {
                        workspace_index,
                        slot: AgentSlotId::from_column_slot(&column.active_slot),
                    },
                    row_index: pane.pos.row,
                    column_index: pane.pos.column,
                    column_id: column.id.clone(),
                    tabs: column
                        .tabs
                        .iter()
                        .map(AgentSlotId::from_column_slot)
                        .collect(),
                })
            })
            .collect();
        let restore_regions = grid
            .restore
            .iter()
            .map(|strip| LayoutRestoreRegion {
                rect: strip.rect,
                target: match strip.target {
                    termframe::widgets::grid::StripTarget::Row(row_index) => {
                        LayoutRestoreTarget::Row {
                            workspace_index,
                            row_index,
                        }
                    }
                    termframe::widgets::grid::StripTarget::Column(pos) => {
                        LayoutRestoreTarget::Column {
                            workspace_index,
                            row_index: pos.row,
                            column_index: pos.column,
                        }
                    }
                },
            })
            .collect();
        AgentPaneLayout {
            panes,
            restore_regions,
        }
    }

    /// 消费所有可见 terminal source 的最小更新。
    ///
    /// 适用场景：PTY 输出变化。示例：Rows 只替换 cache 对应行。
    fn refresh_terminal_updates(&mut self, app: &WorkspaceApp) {
        if app.tui_nmk_active() {
            self.dirty |= self.nmk.update();
            return;
        }
        self.nmk.unmount_terminal();
        if matches!(app.tui_page(), Page::Terminal | Page::Helix) {
            let cache = match app.tui_page() {
                Page::Terminal => self.workspace_terminal.as_mut(),
                Page::Helix => self.helix_terminal.as_mut(),
                Page::Agents | Page::Workflow | Page::Directory => None,
            };
            if let Some(cache) = cache
                && cache.source.update(
                    &mut cache.output_state,
                    &mut cache.frame,
                    cache.scroll_offset,
                )
            {
                self.dirty = true;
            }
            return;
        }
        let mut changed = false;
        for pane in &self.visible_panes {
            let Some(cache) = self.panes.get_mut(&pane.target) else {
                continue;
            };
            if cache.source.update(
                &mut cache.output_state,
                &mut cache.frame,
                cache.scroll_offset,
            ) {
                changed = true;
            }
        }
        if changed {
            self.output_hover = None;
            self.dirty = true;
        }
    }

    /// 仅在屏幕存在 Busy Agent 时低频推进状态动画。
    ///
    /// 适用场景：后台 Busy tab 没有 PTY damage。示例：切到 Idle tab -> Busy tab 仍旋转变色。
    fn refresh_busy_animation(&mut self, app: &WorkspaceApp) {
        if !self.has_visible_busy_agent(app) {
            self.last_busy_frame_at = None;
            return;
        }
        let now = Instant::now();
        if self
            .last_busy_frame_at
            .is_some_and(|last| now.saturating_duration_since(last) < TUI_BUSY_ANIMATION_INTERVAL)
        {
            return;
        }
        self.last_busy_frame_at = Some(now);
        self.busy_frame = self.busy_frame.wrapping_add(1);
        self.dirty = true;
    }

    /// 判断当前 TUI 画面是否包含需要动画的 Busy 状态。
    ///
    /// 适用场景：控制 Busy 动画生命周期。示例：同 column 的非活动 Busy tab -> true。
    fn has_visible_busy_agent(&self, app: &WorkspaceApp) -> bool {
        if app.tui_nmk_active() {
            return app
                .ctl
                .workspace
                .nmk_has_busy_node(app.ctl.active_workspace())
                || app
                    .ctl
                    .current_workspace()
                    .is_some_and(|ws| gsdv_core::nmk_canvas::rechecking(&ws.nmk));
        }
        let pane_busy = self.visible_panes.iter().any(|pane| {
            let slots = if pane.tabs.is_empty() {
                std::slice::from_ref(&pane.target.slot)
            } else {
                pane.tabs.as_slice()
            };
            slots.iter().any(|slot| {
                app.ctl
                    .agent_slot_activity(pane.target.workspace_index, slot)
                    == WorkspaceActivity::Busy
            })
        });
        if pane_busy || app.tui_page() != Page::Agents || self.sidebar_collapsed {
            return pane_busy;
        }
        if app.ctl.router.current().spotlight {
            return app
                .ctl
                .spotlight_agents()
                .iter()
                .any(|entry| entry.activity == WorkspaceActivity::Busy);
        }
        app.ctl
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .any(|(index, workspace)| {
                (!app.ctl.focus_filter_enabled || workspace.focused)
                    && app.ctl.agent_slot_activity(index, &AgentSlotId::Main)
                        == WorkspaceActivity::Busy
            })
    }

    /// 比较 Agent 状态、workspace 和番茄钟摘要，发现变化后标脏。
    ///
    /// 适用场景：Hook 只改 metadata、没有 PTY 输出。示例：Busy -> Idle。
    fn refresh_state_fingerprint(&mut self, app: &WorkspaceApp) {
        let mut next = format!(
            "{}:{:?}:{:?}",
            app.ctl.active_workspace(),
            app.tui_page(),
            app.ctl.top_input_layer()
        );
        if app.tui_page() == Page::Agents {
            next.push_str(&format!(
                ":{}:{}:{:?}:{:?}:{}:{}:{}",
                app.ctl.router.current().spotlight,
                app.ctl.spotlight_rank_mode,
                app.ctl.pomodoro.phase,
                app.ctl.runtime_settings.pomodoro_enabled,
                app.ctl.runtime_settings.pomodoro_work_minutes,
                app.ctl.runtime_settings.pomodoro_rest_minutes,
                app.ctl.runtime_settings.pomodoro_warning_remaining_percent,
            ));
            for (index, workspace) in app
                .ctl
                .workspace
                .slots
                .iter()
                .map(|slot| &slot.data)
                .enumerate()
            {
                next.push_str(&format!(
                    "|{index}:{}:{:?}:{}:{}",
                    workspace.name,
                    workspace.activity,
                    workspace.focused,
                    workspace
                        .subagents
                        .iter()
                        .filter(|agent| agent.workflow_target.is_none())
                        .count()
                ));
                for subagent in workspace
                    .subagents
                    .iter()
                    .filter(|agent| agent.workflow_target.is_none())
                {
                    next.push_str(&format!(":{}:{:?}", subagent.name, subagent.activity));
                }
            }
        } else if let Some(workspace) = app
            .ctl
            .workspace
            .slots
            .get(app.ctl.active_workspace())
            .map(|slot| &slot.data)
        {
            next.push_str(&format!(":{}", workspace.name));
            if app.tui_page() == Page::Workflow {
                for agent in workspace
                    .subagents
                    .iter()
                    .filter(|agent| agent.workflow_target.is_some())
                {
                    next.push_str(&format!(
                        ":{:?}:{:?}",
                        agent.workflow_target, agent.activity
                    ));
                }
            }
        }
        if next != self.state_fingerprint {
            self.state_fingerprint = next;
            self.dirty = true;
        }
    }

    /// Mark a terminal repaint when the shared gallery changes. Example: a new image updates the count.
    fn sync_image_gallery_layer(&mut self, app: &WorkspaceApp) {
        let fingerprint = app
            .ctl
            .image_gallery()
            .map(|(id, gallery)| (id, gallery.paths.len(), gallery.current, gallery.unseen));
        if self.image_gallery_fingerprint != fingerprint {
            self.image_gallery_fingerprint = fingerprint;
            self.dirty = true;
        }
    }

    /// 番茄倒计时只在显示分钟数变化时标记重绘。
    ///
    /// 适用场景：底栏、快捷面板中的番茄钟和全屏 R。示例：25m -> 24m 重绘一次。
    fn refresh_pomodoro_countdown(&mut self, app: &WorkspaceApp) {
        if app.tui_page() != Page::Agents
            && !matches!(app.tui_layer(), Some(TuiLayer::Pomodoro))
            && !matches!(app.ctl.top_input_layer(), Some((_, LayerKind::Pomodoro)))
        {
            return;
        }
        let minute = pomodoro_remaining_minutes(app);
        if minute != self.last_pomodoro_minute {
            self.last_pomodoro_minute = minute;
            self.dirty = true;
        }
    }

    /// 解析 crossterm 事件并返回是否退出。
    ///
    /// 适用场景：主循环。示例：Resize -> 重新布局；Ctrl+Q -> true。
    fn handle_event(&mut self, event: TerminalEvent, app: &mut WorkspaceApp) -> Result<bool> {
        // 原生选区状态机：冻结结束时补绘一帧。
        if self.native_selection.observe(&event) {
            self.dirty = true;
        }
        match event {
            TerminalEvent::Key(key)
                if key.code == KeyCode::Esc
                    && key.kind == KeyEventKind::Repeat
                    && app.ctl.top_input_layer().is_some() => {}
            TerminalEvent::Key(_) | TerminalEvent::Mouse(_) | TerminalEvent::Paste(_)
                if matches!(app.tui_layer(), Some(TuiLayer::Quick(_))) =>
            {
                self.quick_input(event, app);
            }
            TerminalEvent::Key(_) | TerminalEvent::Mouse(_)
                if matches!(app.tui_layer(), Some(TuiLayer::DirectoryPicker(_))) =>
            {
                self.directory_picker_input(event, app);
            }
            TerminalEvent::Resize(width, height) => {
                self.size = (width, height);
                self.renderer.invalidate();
                self.dirty = true;
            }
            TerminalEvent::FocusGained => {
                // 终端重新获得焦点：外部编辑器可能改过可见文件，stat 一次。
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CheckFiles {
                    ws: app.ctl.active_workspace_id(),
                    mode: FileCheckMode::Stat,
                }));
            }
            TerminalEvent::Mouse(event) => self.handle_mouse(event, app),
            TerminalEvent::Paste(text) => self.handle_paste(text, app),
            // The selected CLI owns ordinary keys, including Escape, Tab and kitty release events.
            // Route it before workspace shortcuts so commands typed in the PTY stay in that process.
            // Ctrl+Q quits the app (O-50), as on the Agents and terminal pages: the embedded CLIs
            // run in raw mode, where Ctrl+Q (XON) has no flow-control meaning.
            TerminalEvent::Key(key)
                if app.ctl.top_input_layer().is_none()
                    && self.nmk.terminal_selected(app)
                    && !(key.code == KeyCode::F(8) && key.modifiers.is_empty())
                    && !is_quit_key(&key) =>
            {
                self.nmk.key(key, app);
                self.dirty = true;
            }
            // Shift 本身只驱动原生选区状态机。
            TerminalEvent::Key(key) if is_shift_modifier_key(key.code) => {}
            TerminalEvent::Key(key) if key.kind != KeyEventKind::Release => {
                if matches!(
                    app.ctl.top_input_layer(),
                    Some((_, LayerKind::ImageGallery))
                ) {
                    self.handle_gallery_key(key, app);
                } else if matches!(app.ctl.top_input_layer(), Some((_, LayerKind::Pomodoro))) {
                    self.handle_rest_key(key, app);
                } else if matches!(app.tui_layer(), Some(TuiLayer::Pomodoro)) {
                    self.handle_pomodoro_key(key, app);
                } else if matches!(
                    app.tui_layer(),
                    Some(
                        TuiLayer::Form(_)
                            | TuiLayer::NmkSettings(_)
                            | TuiLayer::Confirm(_)
                            | TuiLayer::MarkdownUnsaved { .. }
                    )
                ) {
                    self.handle_overlay_key(key, app);
                } else if matches!(app.tui_layer(), Some(TuiLayer::Menu(_))) {
                    self.handle_menu_key(key, app);
                } else if matches!(app.ctl.top_input_layer(), Some((_, LayerKind::LivePanel))) {
                    self.handle_live_panel_key(&key, app);
                } else if self.handle_live_panel_key(&key, app) {
                    // Live Panel：F3 / F4 / F6，modal 可见时接管键盘。
                } else if key.code == KeyCode::F(8) && key.modifiers.is_empty() {
                    if let Some(ws) = app
                        .ctl
                        .workspace
                        .slots
                        .get(app.ctl.active_workspace())
                        .map(|slot| &slot.data)
                    {
                        self.apply_hit_action(
                            HitAction::SetNmkMode(ws.path.clone(), ws.nmk.mode.toggled()),
                            0,
                            0,
                            app,
                        );
                    }
                } else if self.handle_global_key(key, app) {
                    return Ok(true);
                } else if app.tui_nmk_active() {
                    if self.markdown_workbenches.focused.as_deref() == Some("nmk-step")
                        && !self.nmk.markdown_area().is_empty()
                    {
                        self.markdown_workbenches.handle_key(key);
                    } else if self.nmk.markdown_area().is_empty() || !self.route_chart_key(&key) {
                        self.nmk.key(key, app);
                    }
                    self.dirty = true;
                } else if self.markdown_workbenches.editing()
                    && self.markdown_workbenches.handle_key(key)
                {
                    self.dirty = true;
                } else if matches!(app.tui_page(), Page::Workflow | Page::Directory)
                    && self.route_chart_key(&key)
                {
                    // 获得焦点的预览图表消费了方向键、缩放或 Esc。
                } else if app.tui_page() == Page::Workflow && !self.visible_panes.is_empty() {
                    if key.code == KeyCode::Enter {
                        self.queue_terminal_key(app, TerminalRemoteKey::Enter);
                    } else if let Some(bytes) = self.terminal_key_bytes(key, KeyTarget::Agent) {
                        self.queue_terminal_bytes(app, bytes);
                    }
                    app.queue_frontend_event(AppEvent::Workspace(
                        WorkspaceEvent::PomodoroInputDetected,
                    ));
                } else if app.tui_page() == Page::Workflow {
                    self.handle_workflow_key(key, app);
                } else if app.tui_page() == Page::Directory {
                    if key.code == KeyCode::Esc {
                        app.set_tui_page(Page::Agents);
                        self.dirty = true;
                    }
                } else if app.tui_page() == Page::Terminal {
                    if key.code == KeyCode::Enter {
                        self.queue_workspace_terminal_bytes(app, vec![b'\r']);
                    } else if let Some(bytes) = self.terminal_key_bytes(key, KeyTarget::Workspace) {
                        self.queue_workspace_terminal_bytes(app, bytes);
                    }
                } else if app.tui_page() == Page::Helix {
                    if key.code == KeyCode::Enter {
                        self.queue_helix_terminal_bytes(app, vec![b'\r']);
                    } else if let Some(bytes) = self.terminal_key_bytes(key, KeyTarget::Helix) {
                        self.queue_helix_terminal_bytes(app, bytes);
                    }
                } else if key.code == KeyCode::Enter {
                    self.queue_terminal_key(app, TerminalRemoteKey::Enter);
                    app.queue_frontend_event(AppEvent::Workspace(
                        WorkspaceEvent::PomodoroInputDetected,
                    ));
                } else if let Some(bytes) = self.terminal_key_bytes(key, KeyTarget::Agent) {
                    self.queue_terminal_bytes(app, bytes);
                    app.queue_frontend_event(AppEvent::Workspace(
                        WorkspaceEvent::PomodoroInputDetected,
                    ));
                }
            }
            _ => {}
        }
        Ok(false)
    }

    /// 处理无浮层时的 TUI 全局按键。
    ///
    /// 适用场景：退出、专注切换、pane 导航。示例：F2 -> spotlight。
    fn handle_global_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) -> bool {
        if is_quit_key(&key) {
            return true;
        }
        if app.tui_page() != Page::Agents {
            return false;
        }
        if key.code == KeyCode::F(2) {
            app.ctl
                .set_spotlight_route(!app.ctl.router.current().spotlight);
            self.spotlight_rank_leader_agent_id = None;
            self.focused_target = if app.ctl.router.current().spotlight {
                app.ctl.spotlight_agents().first().map(|entry| AgentTarget {
                    workspace_index: entry.workspace_index,
                    slot: entry.slot.clone(),
                })
            } else {
                None
            };
            self.dirty = true;
            return false;
        }
        if !app.tui_nmk_active()
            && key.modifiers.contains(KeyModifiers::ALT)
            && matches!(key.code, KeyCode::Up | KeyCode::Down)
        {
            self.cycle_agent(app, key.code == KeyCode::Down);
            return false;
        }
        false
    }

    /// 处理只读 Workflow 浏览器键盘导航。
    ///
    /// 适用场景：Esc 返回、方向键选节点、PageUp/PageDown 滚正文。
    fn handle_workflow_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        match key.code {
            KeyCode::Esc => {
                app.set_tui_page(Page::Agents);
                self.focused_target = None;
            }
            KeyCode::Up | KeyCode::Down => {
                let Some(tree) = app
                    .ctl
                    .workspace
                    .slots
                    .get(app.ctl.active_workspace())
                    .map(|slot| &slot.workflow)
                    .and_then(|state| state.tree.as_ref())
                else {
                    return;
                };
                let rows = workflow_targets(tree);
                if rows.is_empty() {
                    return;
                }
                let current = self
                    .workflow_browser
                    .selected
                    .as_ref()
                    .and_then(|selected| rows.iter().position(|target| target == selected))
                    .unwrap_or(0);
                let next = if key.code == KeyCode::Down {
                    (current + 1) % rows.len()
                } else {
                    (current + rows.len() - 1) % rows.len()
                };
                self.select_workflow_target(app, rows[next].clone());
            }
            KeyCode::PageUp => match self.workflow_browser.selected.as_ref() {
                Some(WorkflowSelectionTarget::Step { .. }) => {
                    self.workflow_browser.step_content_scroll =
                        self.workflow_browser.step_content_scroll.saturating_sub(8);
                }
                Some(WorkflowSelectionTarget::Task { .. }) => {
                    self.workflow_browser.task_scroll =
                        self.workflow_browser.task_scroll.saturating_sub(8);
                }
                _ => {
                    self.workflow_browser.content_scroll =
                        self.workflow_browser.content_scroll.saturating_sub(8);
                }
            },
            KeyCode::PageDown => match self.workflow_browser.selected.as_ref() {
                Some(WorkflowSelectionTarget::Step { .. }) => {
                    self.workflow_browser.step_content_scroll =
                        self.workflow_browser.step_content_scroll.saturating_add(8);
                }
                Some(WorkflowSelectionTarget::Task { .. }) => {
                    self.workflow_browser.task_scroll =
                        self.workflow_browser.task_scroll.saturating_add(8);
                }
                _ => {
                    self.workflow_browser.content_scroll =
                        self.workflow_browser.content_scroll.saturating_add(8);
                }
            },
            _ => {}
        }
        self.dirty = true;
    }

    /// 处理 番茄控制层的直接操作。
    ///
    /// 适用场景：控制层打开。示例：`r` -> 立即休息并进入全屏 R。
    fn handle_pomodoro_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        match key.code {
            KeyCode::Esc => app.close_tui_layer(),
            KeyCode::Char(' ') => app.queue_frontend_event(AppEvent::TuiAction(
                TuiAppAction::SetPomodoroEnabled(!app.ctl.runtime_settings.pomodoro_enabled),
            )),
            KeyCode::Char('w' | 'W') => {
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroWork))
            }
            KeyCode::Char('r' | 'R') => {
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroRest))
            }
            KeyCode::Char('s' | 'S') => {
                app.open_tui_layer(TuiLayer::Form(pomodoro_settings_form(app)));
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// 处理图片画廊键盘翻页和关闭。
    ///
    /// 适用场景：Gallery 独占输入。示例：Right -> 下一张，Esc -> 清空队列。
    fn handle_gallery_key(&mut self, key: KeyEvent, app: &WorkspaceApp) {
        let Some((id, LayerKind::ImageGallery)) = app.ctl.top_input_layer() else {
            return;
        };
        let event = match key.code {
            KeyCode::Left => AppEvent::Workspace(WorkspaceEvent::MoveImageGallery(id, -1)),
            KeyCode::Right => AppEvent::Workspace(WorkspaceEvent::MoveImageGallery(id, 1)),
            KeyCode::Esc | KeyCode::Char('q') => {
                AppEvent::Workspace(WorkspaceEvent::CloseOverlay(id))
            }
            _ => return,
        };
        app.queue_frontend_event(event);
        self.dirty = true;
    }

    /// 处理全屏休息层；Esc 明确结束本轮休息并回到工作阶段。
    ///
    /// 适用场景：Resting 或 ReadyToWork。示例：Esc -> StartPomodoroWork。
    fn handle_rest_key(&mut self, key: KeyEvent, app: &WorkspaceApp) {
        if key.code == KeyCode::Esc {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroWork));

            self.dirty = true;
        }
    }

    /// 处理番茄控制层按钮点击。
    ///
    /// 适用场景：鼠标点击番茄面板。示例：Settings -> 参数表单。
    fn handle_pomodoro_mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        if event.kind != MouseEventKind::Down(MouseButton::Left) {
            return;
        }
        let (x, y, width, _) = pomodoro_panel_rect(self.size);
        let row = y + 7;
        if event.row != row || event.column < x + 2 || event.column >= x + width - 2 {
            return;
        }
        let relative = event.column.saturating_sub(x + 2);
        if relative < 12 {
            app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SetPomodoroEnabled(
                !app.ctl.runtime_settings.pomodoro_enabled,
            )));
        } else if relative < 27 {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroWork));
        } else if relative < 41 {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroRest));
        } else {
            app.open_tui_layer(TuiLayer::Form(pomodoro_settings_form(app)));
        }
        self.dirty = true;
    }

    /// 在当前左侧列表中前后切换 Agent。
    ///
    /// 适用场景：Alt+Up/Down。示例：当前第二项 + Down -> 第三项。
    fn cycle_agent(&mut self, app: &WorkspaceApp, forward: bool) {
        if !app.ctl.router.current().spotlight {
            if self.visible_panes.is_empty() {
                return;
            }
            let current = self
                .visible_panes
                .iter()
                .position(|pane| self.pane_is_focused(app, pane))
                .unwrap_or(0);
            let next = if forward {
                (current + 1) % self.visible_panes.len()
            } else {
                (current + self.visible_panes.len() - 1) % self.visible_panes.len()
            };
            let pane = self.visible_panes[next].clone();
            self.focused_target = Some(pane.target.clone());
            app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SelectAgent {
                workspace_index: pane.target.workspace_index,
                row_index: pane.row_index,
                column_index: pane.column_index,
                slot: pane.target.slot,
            }));
            self.dirty = true;
            return;
        }
        let targets = if app.ctl.router.current().spotlight {
            app.ctl
                .spotlight_agents()
                .into_iter()
                .map(|entry| AgentTarget {
                    workspace_index: entry.workspace_index,
                    slot: entry.slot,
                })
                .collect::<Vec<_>>()
        } else {
            self.visible_panes
                .iter()
                .map(|pane| pane.target.clone())
                .collect::<Vec<_>>()
        };
        if targets.is_empty() {
            return;
        }
        let current = self
            .focused_target
            .as_ref()
            .and_then(|target| targets.iter().position(|item| item == target))
            .unwrap_or(0);
        let next = if forward {
            (current + 1) % targets.len()
        } else {
            (current + targets.len() - 1) % targets.len()
        };
        self.focused_target = Some(targets[next].clone());
        self.dirty = true;
    }

    /// 把普通按键字节投递到现有 terminal AppEvent 路径。
    ///
    /// 适用场景：TUI 无菜单输入。示例：`h` -> 当前 Agent PTY。
    fn terminal_key_bytes(&self, key: KeyEvent, target: KeyTarget) -> Option<Vec<u8>> {
        let source = match target {
            KeyTarget::Agent => self
                .focused_target
                .as_ref()
                .and_then(|target| self.panes.get(target))
                .map(|cache| &cache.source),
            KeyTarget::Workspace => self.workspace_terminal.as_ref().map(|cache| &cache.source),
            KeyTarget::Helix => self.helix_terminal.as_ref().map(|cache| &cache.source),
        };
        let modes = source
            .map(TerminalTuiOutputSource::key_modes)
            .unwrap_or_default();
        termframe::input::encode_key(&key, modes)
    }

    /// 把普通按键字节投递给当前聚焦的 Agent。
    fn queue_terminal_bytes(&mut self, app: &WorkspaceApp, bytes: Vec<u8>) {
        let Some(target) = self.focused_target.clone() else {
            return;
        };
        if let Some(cache) = self.panes.get_mut(&target) {
            snap_terminal_to_live(&cache.source, &mut cache.scroll_offset, &mut cache.frame);
        }
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes {
            ws: app
                .ctl
                .workspace
                .slots
                .get(target.workspace_index)
                .map_or(shared::NO_WORKSPACE, |slot| slot.id),
            target: TerminalSurfaceKind::Agent,
            agent_slot: target.slot,
            bytes,
        }));
    }

    /// 把普通按键字节投递给当前 workspace terminal。
    ///
    /// 适用场景：Terminal 主视图。示例：输入 ls -> Workspace PTY。
    fn queue_workspace_terminal_bytes(&mut self, app: &WorkspaceApp, bytes: Vec<u8>) {
        if let Some(cache) = self.workspace_terminal.as_mut() {
            snap_terminal_to_live(&cache.source, &mut cache.scroll_offset, &mut cache.frame);
        }
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes {
            ws: app.ctl.active_workspace_id(),
            target: TerminalSurfaceKind::Workspace,
            agent_slot: AgentSlotId::Main,
            bytes,
        }));
    }

    /// 把普通按键字节投递给当前 workspace 的 Helix。
    ///
    /// 适用场景：Helix 主视图。示例：输入 `i` -> 进入插入模式。
    fn queue_helix_terminal_bytes(&mut self, app: &WorkspaceApp, bytes: Vec<u8>) {
        if let Some(cache) = self.helix_terminal.as_mut() {
            snap_terminal_to_live(&cache.source, &mut cache.scroll_offset, &mut cache.frame);
        }
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes {
            ws: app.ctl.active_workspace_id(),
            target: TerminalSurfaceKind::Helix,
            agent_slot: AgentSlotId::Main,
            bytes,
        }));
    }

    /// 把 Enter 等特殊键投递到现有 terminal 协议编码路径。
    ///
    /// 适用场景：Codex 开启 kitty keyboard protocol。示例：Enter -> CSI 13u。
    fn queue_terminal_key(&mut self, app: &WorkspaceApp, key: TerminalRemoteKey) {
        let Some(target) = self.focused_target.clone() else {
            return;
        };
        if let Some(cache) = self.panes.get_mut(&target) {
            cache.scroll_offset = 0;
            cache.frame = cache.source.view(0);
        }
        app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::TerminalKey {
            index: target.workspace_index,
            slot: target.slot,
            key,
        }));
    }

    /// 把 bracketed paste 写入表单或当前 Agent。
    ///
    /// 适用场景：终端粘贴。示例：表单打开时粘贴路径不会误发给 Agent。
    fn handle_paste(&mut self, text: String, app: &mut WorkspaceApp) {
        if let Some((id, LayerKind::Native)) = app.ctl.top_input_layer()
            && let Some(TuiLayer::NmkSettings(table)) = app.tui_layer_mut(id)
        {
            table.paste(&text);
            self.dirty = true;
            return;
        }
        if let Some((id, LayerKind::Native)) = app.ctl.top_input_layer()
            && let Some(TuiLayer::Form(form)) = app.tui_layer_mut(id)
            && let Some(FormField::Text { value, .. }) = form.fields.get_mut(form.active)
        {
            value.push_str(&text.replace(['\r', '\n'], ""));
            self.dirty = true;
            return;
        }
        if app.ctl.top_input_layer().is_some() {
            return;
        }
        if app.tui_nmk_active() {
            if self.markdown_workbenches.focused.as_deref() != Some("nmk-step")
                || self.nmk.markdown_area().is_empty()
                || !self.markdown_workbenches.paste(&text)
            {
                self.nmk.paste(&text, app);
            }
            self.dirty = true;
            return;
        }
        if self.markdown_workbenches.paste(&text) {
            self.dirty = true;
            return;
        }
        if matches!(app.tui_page(), Page::Workflow | Page::Directory) {
            return;
        }
        if app.tui_page() == Page::Terminal {
            self.queue_workspace_terminal_bytes(app, text.into_bytes());
            return;
        }
        if app.tui_page() == Page::Helix {
            self.queue_helix_terminal_bytes(app, text.into_bytes());
            return;
        }
        self.queue_terminal_bytes(app, text.into_bytes());
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::PomodoroInputDetected));
    }

    /// Route clicks and scrolls, e.g. a plain right click opens Quick actions.
    fn handle_mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        let right = event.kind == MouseEventKind::Down(MouseButton::Right);
        // The front overlay owns its surface, including clicks outside its dialog.
        if right && app.ctl.top_input_layer().is_some() {
            self.open_quick_actions(app, Vec::new());
            return;
        }
        if event.kind == MouseEventKind::Moved {
            if app.ctl.top_input_layer().is_none()
                && matches!(app.tui_page(), Page::Agents | Page::Workflow)
            {
                self.update_agent_output_hover(event.column, event.row);
            } else if self.output_hover.take().is_some() {
                self.dirty = true;
            }
        }
        if matches!(
            app.tui_layer(),
            Some(
                TuiLayer::Form(_)
                    | TuiLayer::NmkSettings(_)
                    | TuiLayer::Confirm(_)
                    | TuiLayer::MarkdownUnsaved { .. }
            )
        ) {
            self.handle_overlay_mouse(event, app);
            return;
        }
        if matches!(
            app.ctl.top_input_layer(),
            Some((_, LayerKind::ImageGallery))
        ) {
            if let MouseEventKind::Down(MouseButton::Left) = event.kind
                && let Some(action) = self.hit_regions.left_at(event.column, event.row).cloned()
                && matches!(
                    action,
                    HitAction::GalleryMove(..) | HitAction::GalleryClose(_)
                )
            {
                self.apply_hit_action(action, event.column, event.row, app);
            }
            return;
        }
        if matches!(app.tui_layer(), Some(TuiLayer::Pomodoro)) {
            self.handle_pomodoro_mouse(event, app);
            return;
        }
        if matches!(app.ctl.top_input_layer(), Some((_, LayerKind::Pomodoro))) {
            return;
        }
        if matches!(app.tui_layer(), Some(TuiLayer::Menu(_))) {
            match event.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some((id, LayerKind::Native)) = app.ctl.top_input_layer()
                        && let Some(TuiLayer::Menu(menu)) = app.tui_layer_mut(id)
                    {
                        let menu = std::mem::replace(menu, ContextMenu::new(0, 0, Vec::new()));
                        let result = menu.handle_click(event.column, event.row, self.size);
                        self.apply_menu_result(id, result, app);
                    }
                }
                MouseEventKind::ScrollUp => self.move_menu_selection(false, app),
                MouseEventKind::ScrollDown => self.move_menu_selection(true, app),
                _ => {}
            }
            return;
        }
        if matches!(app.ctl.top_input_layer(), Some((_, LayerKind::LivePanel))) {
            self.handle_live_panel_mouse(&event, app);
            return;
        }
        if self.handle_live_panel_mouse(&event, app) {
            if right {
                self.open_quick_actions(app, Vec::new());
            }
            return;
        }
        if app.tui_nmk_active() {
            if self.nmk.markdown_area().contains(event.column, event.row) {
                if right {
                    self.handle_right_click(event, app);
                    return;
                }
                if event.kind == MouseEventKind::Down(MouseButton::Left) {
                    self.nmk.focus_markdown();
                }
                self.handle_column_view_mouse(event, app);
                return;
            }
            if event.kind == MouseEventKind::Down(MouseButton::Left) {
                self.markdown_workbenches.focused = None;
            }
        }
        if app.tui_nmk_active()
            && let Some((path, target)) = match event.kind {
                MouseEventKind::Down(MouseButton::Right) => {
                    self.nmk.menu_at(event.column, event.row)
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    self.nmk.toolbar_at(event.column, event.row)
                }
                _ => None,
            }
            && let Some((index, ws)) = app
                .ctl
                .workspace
                .slots
                .iter()
                .map(|slot| &slot.data)
                .enumerate()
                .find(|(_, ws)| ws.path == path)
        {
            use crate::workspace::nmk_canvas::NmkCanvasAction;
            use nmk::ContextTarget;
            let tr = |key| i18n::text(app.ctl.app_language, key);
            let entry = |label: String, action: NmkCanvasAction| MenuItem {
                label,
                action: Some(MenuAction::NmkGraph(path.to_owned(), action)),
            };
            // Workspace-wide pause or resume, offered from every node menu and the canvas.
            let pause = match &ws.nmk.environment_pause {
                Some(pause) => entry(
                    tr("Resume workspace").into(),
                    NmkCanvasAction::ResumeEnvironment(pause.manager.clone()),
                ),
                None => entry(
                    tr("Pause workspace").into(),
                    NmkCanvasAction::PauseWorkspace,
                ),
            };
            let items = match target {
                ContextTarget::Settings => {
                    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                        RuntimeEvent::Canvas(path.to_owned(), NmkCanvasAction::Models),
                    )));
                    return;
                }
                ContextTarget::Canvas => vec![
                    entry(tr("NMK Settings…").into(), NmkCanvasAction::Models),
                    pause,
                ],
                ContextTarget::Node(id) | ContextTarget::Terminal(id) => {
                    let config = ws.nmk.agent_config(id);
                    let kind = app.ctl.workspace.nmk_agent_kind(ws, id);
                    let owner = AgentMenuOwner::Node(path.to_owned(), id.to_owned());
                    let mut items = agent_controls(
                        &owner,
                        app,
                        Some(kind),
                        config.stopped || !app.ctl.workspace.nmk_host_running(index, id),
                        Some(app.ctl.workspace.nmk_model_effort(ws, id, kind).1.as_str()),
                        (kind == AgentKind::Codex).then_some(true),
                    );
                    if matches!(target, ContextTarget::Node(_))
                        && crate::workspace::nmk_model::NmkRole::of(id)
                            == Some(crate::workspace::nmk_model::NmkRole::N)
                        && let Some(row) = app
                            .ctl
                            .workspace
                            .nmk_requirements(index)
                            .iter()
                            .find(|row| row.id == id)
                    {
                        let commands: Vec<_> =
                            gsdv_core::nmk_canvas::step_menu(row, app.ctl.app_language)
                                .into_iter()
                                .map(|(label, command)| entry(label.to_owned(), command))
                                .collect();
                        if !commands.is_empty() {
                            items.insert(0, menu_separator());
                            items.splice(0..0, commands);
                        }
                    }
                    if ws.nmk.managers.contains_key(id) || ws.nmk.workers.contains_key(id) {
                        items.push(agent_text_menu(
                            tr("Rename agent..."),
                            &owner,
                            AgentTextField::Name,
                            app,
                        ));
                    }
                    items.push(menu_separator());
                    items.push(pause);
                    items
                }
            };
            if right {
                self.open_quick_actions(app, items);
            } else {
                self.open_menu(event.column, event.row, items, app);
            }
            return;
        }
        if right {
            self.handle_right_click(event, app);
            return;
        }
        if app.tui_nmk_active() && self.nmk.mouse(event, app) {
            self.dirty |= event.kind != MouseEventKind::Moved;
            return;
        }
        if matches!(app.tui_page(), Page::Workflow | Page::Directory) {
            self.handle_column_view_mouse(event, app);
            return;
        }
        if app.tui_page() == Page::Terminal {
            self.handle_workspace_terminal_mouse(event, app);
            return;
        }
        if app.tui_page() == Page::Helix {
            self.handle_helix_terminal_mouse(event, app);
            return;
        }
        if matches!(event.kind, MouseEventKind::Moved) {
            let hovered = self
                .splitter_regions
                .iter()
                .rev()
                .find(|region| region.rect.contains(event.column, event.row))
                .map(|region| region.target.clone());
            let hover_position = hovered.as_ref().map(|_| (event.column, event.row));
            if self.splitter_hover != hovered || self.splitter_hover_position != hover_position {
                self.splitter_hover = hovered;
                self.splitter_hover_position = hover_position;
                self.dirty = true;
            }
        }
        if matches!(event.kind, MouseEventKind::Drag(MouseButton::Left))
            && self.splitter_drag.is_some()
        {
            self.handle_splitter_drag(event, app);
            return;
        }
        if matches!(event.kind, MouseEventKind::Up(MouseButton::Left))
            && self.splitter_drag.take().is_some()
        {
            self.dirty = true;
            return;
        }
        if event.kind == MouseEventKind::Down(MouseButton::Left)
            && let Some(region) = self
                .splitter_regions
                .iter()
                .rev()
                .find(|region| region.rect.contains(event.column, event.row))
                .cloned()
        {
            let last_position = match region.target {
                SplitterTarget::Columns { .. } => event.column,
                SplitterTarget::Rows { .. } => event.row,
            };
            self.splitter_drag = Some(SplitterDrag {
                target: region.target,
                last_position,
            });
            self.dirty = true;
            return;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if self.open_agent_output_at(event.column, event.row, app) {
                    return;
                }
                let action = self.hit_regions.left_at(event.column, event.row).cloned();
                if let Some(action) = action {
                    self.apply_hit_action(action, event.column, event.row, app);
                }
            }
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                self.forward_agent_wheel_x(&event, app);
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                if event.column < sidebar_width(self.size.0, self.sidebar_collapsed) {
                    if matches!(event.kind, MouseEventKind::ScrollUp) {
                        self.sidebar_scroll = self.sidebar_scroll.saturating_sub(1);
                    } else {
                        self.sidebar_scroll = self.sidebar_scroll.saturating_add(1);
                    }
                    self.dirty = true;
                } else if let Some(pane) = self
                    .visible_panes
                    .iter()
                    .find(|pane| pane_body_rect(pane).contains(event.column, event.row))
                    .cloned()
                {
                    let body = pane_body_rect(&pane);
                    let delta = if matches!(event.kind, MouseEventKind::ScrollUp) {
                        3
                    } else {
                        -3
                    };
                    let terminal_owns_scroll = self
                        .panes
                        .get(&pane.target)
                        .is_some_and(|cache| cache.frame.terminal_scroll);
                    if terminal_owns_scroll {
                        app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::ScrollAgent {
                            index: pane.target.workspace_index,
                            slot: pane.target.slot.clone(),
                            delta,
                            pointer_cell: Some((
                                event.column.saturating_sub(body.x),
                                event.row.saturating_sub(body.y),
                            )),
                        }));
                    } else if let Some(cache) = self.panes.get_mut(&pane.target) {
                        cache.scroll_offset = if delta > 0 {
                            cache.scroll_offset.saturating_add(delta as usize)
                        } else {
                            cache
                                .scroll_offset
                                .saturating_sub(delta.unsigned_abs() as usize)
                        }
                        .min(cache.frame.max_scroll_offset);
                        cache.frame = cache.source.view(cache.scroll_offset);
                        self.dirty = true;
                    }
                }
            }
            _ => {}
        }
    }

    /// Pick the right-click action at this cell or open Quick actions, e.g. a workspace keeps its own menu.
    fn handle_right_click(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        if let Some(action) = self.hit_regions.right_at(event.column, event.row).cloned() {
            self.apply_hit_action(action, event.column, event.row, app);
        } else {
            self.open_quick_actions(app, Vec::new());
        }
    }

    /// 处理 Workflow tree 选择、菜单与分区滚轮。
    ///
    /// 适用场景：主 tree、task、step tree 和 step Markdown 分别滚动。示例：Agent pane 上横向滚轮 ->
    /// 交给该 Agent 的子程序。
    fn handle_column_view_mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        if self.route_chart_mouse(&event) {
            return;
        }
        if let MouseEventKind::Down(MouseButton::Left) = event.kind {
            if self.open_agent_output_at(event.column, event.row, app) {
                return;
            }
            let action = self.hit_regions.left_at(event.column, event.row).cloned();
            if let Some(action) = action {
                self.apply_hit_action(action, event.column, event.row, app);
            }
            return;
        }
        if matches!(
            event.kind,
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
        ) {
            self.forward_agent_wheel_x(&event, app);
            return;
        }
        let direction = match event.kind {
            MouseEventKind::ScrollUp => -3_i32,
            MouseEventKind::ScrollDown => 3_i32,
            _ => return,
        };
        if let Some(pane) = self
            .visible_panes
            .iter()
            .find(|pane| pane_body_rect(pane).contains(event.column, event.row))
        {
            let body = pane_body_rect(pane);
            let delta = if matches!(event.kind, MouseEventKind::ScrollUp) {
                3
            } else {
                -3
            };
            let terminal_owns_scroll = self
                .panes
                .get(&pane.target)
                .is_some_and(|cache| cache.frame.terminal_scroll);
            if terminal_owns_scroll {
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::ScrollAgent {
                    index: pane.target.workspace_index,
                    slot: pane.target.slot.clone(),
                    delta,
                    pointer_cell: Some((
                        event.column.saturating_sub(body.x),
                        event.row.saturating_sub(body.y),
                    )),
                }));
            } else if let Some(cache) = self.panes.get_mut(&pane.target) {
                cache.scroll_offset = if delta > 0 {
                    cache.scroll_offset.saturating_add(delta as usize)
                } else {
                    cache
                        .scroll_offset
                        .saturating_sub(delta.unsigned_abs() as usize)
                }
                .min(cache.frame.max_scroll_offset);
                cache.frame = cache.source.view(cache.scroll_offset);
                self.dirty = true;
            }
            return;
        }
        let markdown_key = self.hit_regions.iter().rev().find_map(|region| {
            if !region.rect.contains(event.column, event.row) {
                return None;
            }
            match region.left.as_ref() {
                Some(HitAction::MarkdownPlaceCursor { key, .. }) => Some(key.clone()),
                _ => None,
            }
        });
        if let Some(key) = markdown_key
            && self.markdown_workbenches.scroll(&key, direction)
        {
            self.dirty = true;
            return;
        }
        let apply_scroll = |scroll: &mut usize| {
            *scroll = if direction.is_negative() {
                scroll.saturating_sub(direction.unsigned_abs() as usize)
            } else {
                scroll.saturating_add(direction as usize)
            };
        };
        if app.tui_page() == Page::Directory {
            apply_scroll(&mut self.directory_browser.content_scroll);
        } else if event.row < self.size.1.saturating_sub(1) {
            apply_scroll(&mut self.workflow_browser.content_scroll);
            apply_scroll(&mut self.workflow_browser.task_scroll);
            apply_scroll(&mut self.workflow_browser.step_content_scroll);
        }
        self.dirty = true;
    }

    /// 处理 workspace terminal 的退出按钮和滚轮。
    ///
    /// 适用场景：shell scrollback 或鼠标模式程序。示例：滚轮向上 -> ScrollWorkspace(+3)；
    /// 横向滚轮 -> `TerminalMouse`（子程序开着鼠标上报时收到 66 / 67）。
    fn handle_workspace_terminal_mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        if let MouseEventKind::Down(MouseButton::Left) = event.kind {
            let action = self.hit_regions.left_at(event.column, event.row).cloned();
            if let Some(action) = action {
                self.apply_hit_action(action, event.column, event.row, app);
            }
            return;
        }
        if matches!(
            event.kind,
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
        ) {
            queue_terminal_mouse(
                app,
                TerminalSurface::Workspace {
                    index: app.ctl.active_workspace(),
                },
                &event,
                (0, 0),
            );
            return;
        }
        let delta = match event.kind {
            MouseEventKind::ScrollUp => 3,
            MouseEventKind::ScrollDown => -3,
            _ => return,
        };
        let terminal_owns_scroll = self
            .workspace_terminal
            .as_ref()
            .is_some_and(|cache| cache.frame.terminal_scroll);
        if terminal_owns_scroll {
            app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::ScrollWorkspace {
                index: app.ctl.active_workspace(),
                delta,
                pointer_cell: Some((event.column, event.row)),
            }));
        } else if let Some(cache) = self.workspace_terminal.as_mut() {
            cache.scroll_offset = if delta > 0 {
                cache.scroll_offset.saturating_add(delta as usize)
            } else {
                cache
                    .scroll_offset
                    .saturating_sub(delta.unsigned_abs() as usize)
            }
            .min(cache.frame.max_scroll_offset);
            cache.frame = cache.source.view(cache.scroll_offset);
            self.dirty = true;
        }
    }

    /// 处理 Helix 的底栏按钮、鼠标动作和滚轮。
    ///
    /// 适用场景：Helix 鼠标模式。示例：左键点击第 8 行 -> 光标定位到第 8 行；横向滚轮 -> `TerminalMouse`。
    fn handle_helix_terminal_mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        if let MouseEventKind::Down(MouseButton::Left) = event.kind {
            let action = self.hit_regions.left_at(event.column, event.row).cloned();
            if let Some(action) = action {
                self.apply_hit_action(action, event.column, event.row, app);
                self.helix_primary_mouse_down = false;
                return;
            }
            if event.row < self.size.1.saturating_sub(1) {
                self.helix_primary_mouse_down = true;
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::HelixMouse {
                    index: app.ctl.active_workspace(),
                    kind: TerminalTuiMouseKind::Press,
                    column: event.column,
                    row: event.row,
                }));
            }
            return;
        }
        let mouse_kind = match event.kind {
            MouseEventKind::Drag(MouseButton::Left) if self.helix_primary_mouse_down => {
                Some(TerminalTuiMouseKind::Drag)
            }
            MouseEventKind::Up(MouseButton::Left) if self.helix_primary_mouse_down => {
                self.helix_primary_mouse_down = false;
                Some(TerminalTuiMouseKind::Release)
            }
            _ => None,
        };
        if let Some(kind) = mouse_kind {
            // 触发条件：按下始于 Helix，但拖动或松开落到底栏。
            // 不能丢弃松开事件：Helix 会继续认为主键处于按下状态。
            // 防止回归：底栏仍由外层处理，同时 PTY 鼠标状态不会卡住。
            let row = event.row.min(self.size.1.saturating_sub(2));
            app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::HelixMouse {
                index: app.ctl.active_workspace(),
                kind,
                column: event.column,
                row,
            }));
            return;
        }
        if matches!(
            event.kind,
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
        ) {
            queue_terminal_mouse(
                app,
                TerminalSurface::Helix {
                    index: app.ctl.active_workspace(),
                },
                &event,
                (0, 0),
            );
            return;
        }
        let delta = match event.kind {
            MouseEventKind::ScrollUp => 3,
            MouseEventKind::ScrollDown => -3,
            _ => return,
        };
        let terminal_owns_scroll = self
            .helix_terminal
            .as_ref()
            .is_some_and(|cache| cache.frame.terminal_scroll);
        if terminal_owns_scroll {
            app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::ScrollHelix {
                index: app.ctl.active_workspace(),
                delta,
                pointer_cell: Some((event.column, event.row)),
            }));
        } else if let Some(cache) = self.helix_terminal.as_mut() {
            cache.scroll_offset = if delta > 0 {
                cache.scroll_offset.saturating_add(delta as usize)
            } else {
                cache
                    .scroll_offset
                    .saturating_sub(delta.unsigned_abs() as usize)
            }
            .min(cache.frame.max_scroll_offset);
            cache.frame = cache.source.view(cache.scroll_offset);
            self.dirty = true;
        }
    }

    /// 指针下 Agent pane 的横向滚轮交给其子程序（没有 pane 时忽略）。
    ///
    /// 适用场景：Agents / Workflow 页的 Agent pane。示例：pane 正文从 (40, 3) 起，在 (45, 5) 横向右滚 ->
    /// `TerminalMouse { Agent, ScrollRight, column 5, row 2 }`。
    fn forward_agent_wheel_x(&self, event: &MouseEvent, app: &WorkspaceApp) {
        let Some(pane) = self
            .visible_panes
            .iter()
            .find(|pane| pane_body_rect(pane).contains(event.column, event.row))
        else {
            return;
        };
        let body = pane_body_rect(pane);
        queue_terminal_mouse(
            app,
            TerminalSurface::Agent {
                index: pane.target.workspace_index,
                slot: pane.target.slot.clone(),
            },
            event,
            (body.x, body.y),
        );
    }

    /// 解析 Agent pane 字符坐标并投递输出点击动作。
    ///
    /// 适用场景：左键点击 URL 或路径。示例：`README.md:8` -> 后台分类。
    fn open_agent_output_at(&self, column: u16, row: u16, app: &WorkspaceApp) -> bool {
        let Some((target, _, matched)) = self.agent_output_match_at(column, row) else {
            return false;
        };
        app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenTerminalOutput {
            index: target.workspace_index,
            slot: target.slot,
            click: matched.click,
        }));
        true
    }

    /// 更新 Agent 输出 hover token；无命中时立即移除下划线。
    ///
    /// 适用场景：Mouse Moved。示例：路径 -> underline，空白 -> None。
    fn update_agent_output_hover(&mut self, column: u16, row: u16) {
        let next = self
            .agent_output_match_at(column, row)
            .map(|(target, row, matched)| AgentOutputHover {
                target,
                row,
                start_column: matched.start_column,
                end_column: matched.end_column,
            });
        if next != self.output_hover {
            self.output_hover = next;
            self.dirty = true;
        }
    }

    /// 返回屏幕字符位置对应的 Agent 输出目标及 token 范围。
    ///
    /// 适用场景：hover 与 click 共用。示例：pane 路径行 -> target + match。
    fn agent_output_match_at(
        &self,
        column: u16,
        row: u16,
    ) -> Option<(AgentTarget, usize, TerminalTuiOutputMatch)> {
        let pane = self
            .visible_panes
            .iter()
            .find(|pane| pane_body_rect(pane).contains(column, row))?;
        let body = pane_body_rect(pane);
        let line = self.renderer.previous().get(usize::from(row))?;
        let local_column = usize::from(column.saturating_sub(body.x));
        let local_row = usize::from(row.saturating_sub(body.y));
        let ansi_row = line
            .overlays
            .iter()
            .rev()
            .find(|overlay| overlay.x == body.x)
            .map(|overlay| &*overlay.text)?;
        let cache = self.panes.get(&pane.target)?;
        let matched = cache.source.output_match_in_row(ansi_row, local_column)?;
        Some((pane.target.clone(), local_row, matched))
    }

    /// 把一次 splitter 鼠标拖动转换成布局权重 AppEvent。
    ///
    /// 适用场景：左键保持期间的 Drag 事件。示例：column x 从 80 到 83 -> delta=3。
    fn handle_splitter_drag(&mut self, event: MouseEvent, app: &WorkspaceApp) {
        let Some(drag) = self.splitter_drag.as_mut() else {
            return;
        };
        let position = match drag.target {
            SplitterTarget::Columns { .. } => event.column,
            SplitterTarget::Rows { .. } => event.row,
        };
        let delta = i32::from(position) - i32::from(drag.last_position);
        drag.last_position = position;
        let delta = i16::try_from(delta).unwrap_or(if delta.is_negative() {
            i16::MIN
        } else {
            i16::MAX
        });
        if delta == 0 {
            return;
        }
        let action = match drag.target.clone() {
            SplitterTarget::Columns {
                workspace_index,
                row_index,
                left_index,
                right_index,
                content_width,
            } => TuiAppAction::ResizeColumns {
                index: workspace_index,
                row_index,
                left_index,
                right_index,
                delta,
                content_width,
            },
            SplitterTarget::Rows {
                workspace_index,
                top_index,
                bottom_index,
                content_height,
            } => TuiAppAction::ResizeRows {
                index: workspace_index,
                top_index,
                bottom_index,
                delta,
                content_height,
            },
        };
        app.queue_frontend_event(AppEvent::TuiAction(action));
        self.dirty = true;
    }

    /// 处理表单字段、提交/取消与确认框鼠标点击。
    ///
    /// 适用场景：modal 已打开。示例：点击 Choice 字段 -> 选中并切到下一项。
    fn handle_overlay_mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) {
        if event.kind != MouseEventKind::Down(MouseButton::Left) {
            return;
        }
        let Some((id, LayerKind::Native)) = app.ctl.top_input_layer() else {
            return;
        };
        let language = app.ctl.app_language;
        let Some(layer) = app.tui_layer_mut(id) else {
            return;
        };
        let mut keep = true;
        let mut markdown_decision = None;
        let mut kind_before = None;
        let form_event = match layer {
            TuiLayer::Confirm(confirm) => {
                Some(confirm.handle_click(event.column, event.row, self.size))
            }
            TuiLayer::Form(form) => {
                kind_before = add_agent_form_kind(form);
                Some(form.handle_click(event.column, event.row, self.size))
            }
            TuiLayer::NmkSettings(table) => {
                let outcome = table.click(event.column, event.row, id, self.size, language);
                self.finish_nmk_settings(id, outcome, app);
                return;
            }
            _ => None,
        };
        if let Some(event) = form_event {
            refresh_agent_provider_field(app, id, kind_before);
            self.finish_form_event(id, event, app);
            return;
        }
        match layer {
            TuiLayer::MarkdownUnsaved { pending, x, y } => {
                let width = 52_u16.min(self.size.0.saturating_sub(4));
                let dialog_x = self.size.0.saturating_sub(width) / 2;
                let dialog_y = self.size.1.saturating_sub(6) / 2;
                if event.row == dialog_y + 4 {
                    if event.column >= dialog_x + 2 && event.column < dialog_x + 8 {
                        markdown_decision = Some((true, (**pending).clone(), *x, *y));
                        keep = false;
                    } else if event.column >= dialog_x + 10 && event.column < dialog_x + 19 {
                        markdown_decision = Some((false, (**pending).clone(), *x, *y));
                        keep = false;
                    } else if event.column >= dialog_x + 21 {
                        keep = false;
                    }
                }
            }
            _ => keep = false,
        }
        if !keep {
            app.ctl.overlays.remove(id);
        }
        if let Some((save, pending, x, y)) = markdown_decision {
            if save {
                self.save_dirty_workbenches(app);
                self.pending_markdown_navigation = Some(PendingMarkdownNavigation {
                    action: pending,
                    x,
                    y,
                });
            } else {
                self.discard_dirty_workbenches();
                self.apply_hit_action(pending, x, y, app);
            }
        }
        self.dirty = true;
    }

    /// 同步选择 Workflow 目标，并通过唯一事件队列更新共享 UI 状态。
    ///
    /// 适用场景：鼠标、键盘和右键菜单选择节点。示例：点击 task -> 共享状态打开 task。
    fn select_workflow_target(&mut self, app: &WorkspaceApp, target: WorkflowSelectionTarget) {
        self.workflow_browser.selected = Some(target.clone());
        self.workflow_browser.content_scroll = 0;
        self.workflow_browser.task_scroll = 0;
        self.workflow_browser.step_content_scroll = 0;
        app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenWorkflowTarget {
            index: app.ctl.active_workspace(),
            target,
        }));
        self.dirty = true;
    }

    /// 执行点击区域动作或打开对应菜单。
    ///
    /// 适用场景：鼠标 Down。示例：左键 pane -> 聚焦输入目标。
    fn apply_hit_action(&mut self, action: HitAction, x: u16, y: u16, app: &mut WorkspaceApp) {
        if let HitAction::NmkCanvas(
            path,
            gsdv_core::nmk_canvas::NmkCanvasAction::PreviewStep(Some(id)),
        ) = &action
            && app
                .ctl
                .workspace
                .nmk_view(path)
                .is_some_and(|view| view.preview_step.as_ref() == Some(id))
        {
            return;
        }
        if matches!(
            action,
            HitAction::NmkCanvas(_, _)
                | HitAction::SelectWorkspace(_)
                | HitAction::SelectWorkflow(_)
                | HitAction::SetNmkMode(_, _)
                | HitAction::SelectDirectory { .. }
                | HitAction::OpenDirectoryMarkdown(_)
                | HitAction::UseWorkspaceDirectory(_)
                | HitAction::ExitAuxiliaryView
                | HitAction::OpenWorkflow
                | HitAction::OpenDirectory
                | HitAction::OpenWorkspaceTerminal
                | HitAction::OpenWorkspaceHelix
        ) && self
            .markdown_workbenches
            .items
            .values()
            .any(MarkdownWorkbench::dirty)
        {
            app.open_tui_layer(TuiLayer::MarkdownUnsaved {
                pending: Box::new(action),
                x,
                y,
            });
            self.dirty = true;
            return;
        }
        match action {
            HitAction::NmkCanvas(path, action) => {
                if app
                    .ctl
                    .current_workspace()
                    .is_some_and(|ws| ws.path == path)
                {
                    self.markdown_workbenches.focused = None;
                    self.nmk.apply_graph_action(action, app);
                    self.dirty = true;
                }
            }
            HitAction::CloseNmkTerminal => {
                self.nmk
                    .key(KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE), app);
                self.dirty = true;
            }
            HitAction::OpenNmkOverview(workspace) => {
                use gsdv_core::workspace::controller::OverviewEvent;
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::NmkOverview(
                    OverviewEvent::Open {
                        workspace,
                        panel: gsdv_core::nmk_overview::DEFAULT_PANEL.to_owned(),
                        reply: None,
                    },
                )));
                self.dirty = true;
            }
            HitAction::SetNmkMode(path, mode) => {
                if let Some(index) = app
                    .ctl
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .position(|ws| ws.path == path)
                {
                    app.ctl.set_spotlight_route(false);
                    app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SelectWorkspace(
                        index,
                    )));
                    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                        RuntimeEvent::Mode(path, mode),
                    )));
                    app.set_tui_page(Page::Agents);
                    self.dirty = true;
                }
            }
            HitAction::SelectWorkspace(index) => {
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SelectWorkspace(index)));
                self.dirty = true;
            }
            HitAction::SelectAgent {
                target,
                row_index,
                column_index,
            } => {
                self.focused_target = Some(target.clone());
                let action = if app.ctl.router.current().spotlight {
                    TuiAppAction::SelectSpotlightAgent {
                        workspace_index: target.workspace_index,
                        slot: target.slot,
                    }
                } else {
                    TuiAppAction::SelectAgent {
                        workspace_index: target.workspace_index,
                        row_index,
                        column_index,
                        slot: target.slot,
                    }
                };
                app.queue_frontend_event(AppEvent::TuiAction(action));
                self.dirty = true;
            }
            HitAction::WorkspaceMenu(index) => self.open_workspace_menu(x, y, app, index),
            HitAction::AgentMenu(context) => self.open_agent_actions(app, context),
            HitAction::PaneMenu(context) => self.open_pane_actions(app, context),
            HitAction::ExpandAgentRow {
                workspace_index,
                row_index,
            } => {
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SetRowCollapsed {
                    index: workspace_index,
                    row_index,
                    collapsed: false,
                }));
                self.dirty = true;
            }
            HitAction::ExpandAgentColumn {
                workspace_index,
                row_index,
                column_index,
            } => {
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SetColumnCollapsed {
                    index: workspace_index,
                    row_index,
                    column_index,
                    collapsed: false,
                }));
                self.dirty = true;
            }
            HitAction::ToggleSpotlight => {
                app.ctl
                    .set_spotlight_route(!app.ctl.router.current().spotlight);
                self.spotlight_rank_leader_agent_id = None;
                self.focused_target = None;
                self.dirty = true;
            }
            HitAction::ToggleSpotlightRankMode => {
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::SetSpotlightRankMode(
                    !app.ctl.spotlight_rank_mode,
                )));
                self.spotlight_rank_leader_agent_id = None;
                self.dirty = true;
            }
            HitAction::ToggleSidebar => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.sidebar_scroll = 0;
                self.dirty = true;
            }
            HitAction::RefreshFiles => {
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CheckFiles {
                    ws: app.ctl.active_workspace_id(),
                    mode: FileCheckMode::Force,
                }));
            }
            HitAction::NewWorkspace => self.open_workspace_picker(app),
            HitAction::UseWorkspaceDirectory(path) => {
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::AddWorkspace(path)));
                self.dirty = true;
            }
            HitAction::DirectoryActions { depth, key } => {
                self.open_directory_actions(depth, key, app)
            }
            HitAction::PomodoroMenu => self.open_pomodoro_menu(x, y, app),
            HitAction::OpenSettings => {
                app.open_tui_layer(TuiLayer::Form(network_settings_form(app)));
                self.dirty = true;
            }
            HitAction::OpenWorkflow => {
                app.set_tui_page(Page::Workflow);
                self.workflow_browser.workspace = None;
                self.dirty = true;
            }
            HitAction::OpenDirectory => {
                app.set_tui_page(Page::Directory);
                self.directory_browser.workspace = None;
                self.dirty = true;
            }
            HitAction::OpenWorkspaceTerminal => {
                app.set_tui_page(Page::Terminal);
                self.dirty = true;
            }
            HitAction::OpenWorkspaceHelix => {
                app.set_tui_page(Page::Helix);
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenWorkspaceHelix {
                    index: app.ctl.active_workspace(),
                }));
                self.dirty = true;
            }
            HitAction::ExitAuxiliaryView => {
                app.set_tui_page(Page::Agents);
                self.focused_target = None;
                self.dirty = true;
            }
            HitAction::SelectWorkflow(target) => {
                self.select_workflow_target(app, target);
            }
            HitAction::WorkflowMenu(context) => self.open_workflow_menu(x, y, context, app),
            HitAction::SelectDirectory { depth, key } => {
                self.directory_browser.selected_dirs.truncate(depth);
                self.directory_browser.selected_dirs.push(key.clone());
                self.directory_browser.selected_file = None;
                self.directory_browser.content_scroll = 0;
                app.queue_frontend_event(AppEvent::TuiAction(
                    TuiAppAction::ExpandOutlineDirectory {
                        index: app.ctl.active_workspace(),
                        key,
                    },
                ));
                self.dirty = true;
            }
            HitAction::OpenDirectoryMarkdown(path) => {
                self.directory_browser.selected_file = Some(path.clone());
                self.directory_browser.content_scroll = 0;
                app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenMarkdown {
                    index: app.ctl.active_workspace(),
                    path,
                }));
                self.dirty = true;
            }
            HitAction::MarkdownPreview(key) => {
                if let Some(item) = self.markdown_workbenches.items.get_mut(&key) {
                    item.mode = MarkdownWorkbenchMode::Preview;
                    item.editor.scroll = 0;
                }
                self.markdown_workbenches.focused = None;
                self.dirty = true;
            }
            HitAction::MarkdownEdit(key) => {
                let target = self
                    .markdown_workbenches
                    .items
                    .get(&key)
                    .filter(|item| item.editable)
                    .map(|item| item.target.clone());
                if let Some(item) = self.markdown_workbenches.items.get_mut(&key)
                    && item.editable
                {
                    item.mode = MarkdownWorkbenchMode::Edit;
                    item.editor.cursor = item.editor.cursor.min(item.editor.text.len());
                    item.editor.follow_cursor = true;
                    self.markdown_workbenches.focused = Some(key.clone());
                }
                match target {
                    Some(MarkdownWorkbenchTarget::Document(path)) => {
                        app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenMarkdown {
                            index: app.ctl.active_workspace(),
                            path,
                        }));
                    }
                    Some(MarkdownWorkbenchTarget::Workflow(target)) => {
                        app.queue_frontend_event(AppEvent::TuiAction(
                            TuiAppAction::OpenWorkflowTarget {
                                index: app.ctl.active_workspace(),
                                target,
                            },
                        ));
                    }
                    None => {}
                }
                self.dirty = true;
            }
            HitAction::MarkdownPlaceCursor {
                key,
                origin_x,
                origin_y,
            } => {
                if self.markdown_workbenches.place_cursor(
                    &key,
                    x.saturating_sub(origin_x),
                    y.saturating_sub(origin_y),
                ) {
                    self.dirty = true;
                }
            }
            HitAction::MarkdownSave(key) => {
                let request = self.markdown_workbenches.items.get(&key).and_then(|item| {
                    (item.editable && item.dirty())
                        .then(|| (item.target.clone(), item.editor.text.clone()))
                });
                if let Some((target, text)) = request {
                    let action = match target {
                        MarkdownWorkbenchTarget::Document(path) => TuiAppAction::SaveMarkdown {
                            index: app.ctl.active_workspace(),
                            path,
                            text,
                        },
                        MarkdownWorkbenchTarget::Workflow(target) => {
                            TuiAppAction::SaveWorkflowMarkdown {
                                index: app.ctl.active_workspace(),
                                target,
                                text,
                            }
                        }
                    };
                    if let Some(item) = self.markdown_workbenches.items.get_mut(&key) {
                        item.saving = true;
                    }
                    app.queue_frontend_event(AppEvent::TuiAction(action));
                }
                self.dirty = true;
            }
            HitAction::MarkdownDiscard(key) => {
                if let Some(item) = self.markdown_workbenches.items.get_mut(&key) {
                    item.editor.text = item.saved_text.clone();
                    item.editor.cursor = item.editor.text.len();
                    item.editor.scroll = 0;
                    item.saving = false;
                }
                self.dirty = true;
            }
            HitAction::MarkdownExit(key) => {
                if let Some(item) = self.markdown_workbenches.items.get_mut(&key) {
                    item.mode = MarkdownWorkbenchMode::Preview;
                }
                if self.markdown_workbenches.focused.as_deref() == Some(&key) {
                    self.markdown_workbenches.focused = None;
                }
                self.dirty = true;
            }
            HitAction::ChartArea(_) => {}
            HitAction::GalleryMove(id, delta) => {
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::MoveImageGallery(
                    id, delta,
                )));
                self.dirty = true;
            }
            HitAction::GalleryClose(id) => {
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CloseOverlay(id)));
                self.dirty = true;
            }
        }
    }

    /// 打开 Workflow 节点菜单。
    ///
    /// 适用场景：右键 Repo/Project/Task/Step。示例：Task -> Add step/Delete task。
    fn open_workflow_menu(
        &mut self,
        x: u16,
        y: u16,
        context: WorkflowMenuContext,
        app: &mut WorkspaceApp,
    ) {
        let tr = |key| i18n::text(app.ctl.app_language, key);
        let mut items = vec![
            MenuItem {
                label: tr("Open").to_string(),
                action: Some(MenuAction::SelectWorkflow(context.target.clone())),
            },
            MenuItem {
                label: tr("Copy path").to_string(),
                action: Some(MenuAction::CopyText(context.copy_path)),
            },
        ];
        let index = app.ctl.active_workspace();
        let tree = app
            .ctl
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .and_then(|state| state.tree.as_ref());
        if let Some(tree) = tree {
            if let Some(binding) =
                crate::workspace::workflow::workflow_agent_binding(tree, &context.target)
            {
                let existing =
                    app.ctl
                        .workspace
                        .slots
                        .get(index)
                        .map(|slot| &slot.data)
                        .and_then(|workspace| {
                            workspace.subagents.iter().find(|agent| {
                                agent.workflow_target.as_ref() == Some(&binding.target)
                            })
                        });
                items.push(menu_separator());
                if existing.is_some() {
                    items.push(menu_queue(
                        tr("Agent"),
                        TuiAppAction::OpenWorkflowAgent {
                            index,
                            target: context.target.clone(),
                        },
                    ));
                    items.push(menu_queue(
                        tr("Destroy Agent"),
                        TuiAppAction::DestroyWorkflowAgent {
                            index,
                            target: binding.target,
                        },
                    ));
                } else {
                    let kind = app
                        .ctl
                        .workspace
                        .slots
                        .get(index)
                        .map(|slot| &slot.data)
                        .map(|workspace| workspace.agent_kind)
                        .unwrap_or(app.ctl.default_agent_kind);
                    items.push(MenuItem {
                        label: tr("Agent...").to_string(),
                        action: Some(MenuAction::Form(workflow_agent_form(
                            index, binding, kind, app,
                        ))),
                    });
                }
            }
            match &context.target {
                WorkflowSelectionTarget::WorkspaceRoot { root_path } => {
                    if let Some(owner) =
                        workflow_trees(tree).find(|candidate| &candidate.root_path == root_path)
                    {
                        items.push(menu_separator());
                        items.push(MenuItem {
                            label: tr("Add project...").to_string(),
                            action: Some(MenuAction::Form(workflow_add_project_form(
                                app.ctl.app_language,
                                index,
                                owner.spec_path.clone(),
                            ))),
                        });
                    }
                }
                WorkflowSelectionTarget::Project { root_path } => {
                    let owner = workflow_trees(tree).find_map(|candidate| {
                        candidate
                            .projects
                            .iter()
                            .find(|project| &project.root_path == root_path)
                            .map(|project| (candidate, project))
                    });
                    if let Some((owner, project)) = owner {
                        let project_path = owner.spec_path.join("ps").join(&project.key);
                        items.push(menu_separator());
                        items.push(MenuItem {
                            label: tr("Add task...").to_string(),
                            action: Some(MenuAction::Form(workflow_add_task_form(
                                app.ctl.app_language,
                                index,
                                owner.spec_path.clone(),
                                project.key.clone(),
                            ))),
                        });
                        items.push(menu_confirm(
                            tr("Delete project"),
                            &i18n::text_with_arg(
                                app.ctl.app_language,
                                "Delete workflow project '{name}' and all tasks?",
                                "{name}",
                                &project.label,
                            ),
                            TuiAppAction::WorkflowMutation {
                                index,
                                request: WorkflowMutationRequest::DeleteProject { project_path },
                            },
                        ));
                    }
                }
                WorkflowSelectionTarget::Task { task_path } => {
                    if let Some(task) = workflow_tasks(tree).find(|task| &task.path == task_path) {
                        items.push(menu_separator());
                        items.push(MenuItem {
                            label: tr("Add step...").to_string(),
                            action: Some(MenuAction::Form(workflow_add_step_form(
                                app.ctl.app_language,
                                index,
                                task.path.clone(),
                            ))),
                        });
                        items.push(menu_confirm(
                            tr("Delete task"),
                            &i18n::text_with_arg(
                                app.ctl.app_language,
                                "Delete workflow task '{name}'?",
                                "{name}",
                                &task.label,
                            ),
                            TuiAppAction::WorkflowMutation {
                                index,
                                request: WorkflowMutationRequest::DeleteTask {
                                    task_path: task.path.clone(),
                                },
                            },
                        ));
                    }
                }
                WorkflowSelectionTarget::Step {
                    task_path,
                    step_path,
                } => {
                    items.push(menu_separator());
                    items.push(menu_confirm(
                        tr("Delete step"),
                        tr("Delete this workflow step and its children?"),
                        TuiAppAction::WorkflowMutation {
                            index,
                            request: WorkflowMutationRequest::DeleteStep {
                                task_path: task_path.clone(),
                                step_path: step_path.clone(),
                            },
                        },
                    ));
                }
            }
        }
        self.open_menu(x, y, items, app);
    }

    /// 打开 workspace 右键菜单。
    ///
    /// 适用场景：rail 行右键。示例：本地 workspace -> Change directory。
    fn open_workspace_menu(&mut self, x: u16, y: u16, app: &mut WorkspaceApp, index: usize) {
        let tr = |key| i18n::text(app.ctl.app_language, key);
        let Some(workspace) = app.ctl.workspace.slots.get(index).map(|slot| &slot.data) else {
            return;
        };
        let mut items = vec![
            menu_queue(tr("Open"), TuiAppAction::SelectWorkspace(index)),
            MenuItem {
                label: if workspace.nmk.mode.is_nmk() {
                    tr("Agents")
                } else {
                    "N:M:K"
                }
                .into(),
                action: Some(MenuAction::SetNmkMode(
                    workspace.path.clone(),
                    workspace.nmk.mode.toggled(),
                )),
            },
            menu_queue(
                if workspace.focused {
                    tr("Unfocus workspace")
                } else {
                    tr("Focus workspace")
                },
                TuiAppAction::ToggleWorkspaceFocus(index),
            ),
            menu_queue(
                tr("Expand all Agent panes"),
                TuiAppAction::ExpandAllAgents { index },
            ),
        ];
        items.push(MenuItem {
            label: tr("Change directory...").to_string(),
            action: Some(MenuAction::Form(change_workspace_path_form(
                app.ctl.app_language,
                index,
            ))),
        });
        items.push(MenuItem {
            label: tr("Close workspace").to_string(),
            action: Some(MenuAction::Confirm {
                message: i18n::text_with_arg(
                    app.ctl.app_language,
                    "Close workspace '{name}'?",
                    "{name}",
                    &workspace.name,
                ),
                action: TuiAppAction::CloseWorkspace(index),
            }),
        });
        self.open_menu(x, y, items, app);
    }

    /// Open Quick actions for the clicked Agent, e.g. a stopped tab offers Start agent.
    fn open_agent_actions(&mut self, app: &mut WorkspaceApp, context: AgentMenuContext) {
        let tr = |key| i18n::text(app.ctl.app_language, key);
        let target = &context.target;
        let workflow_target = match &target.slot {
            AgentSlotId::Subagent(id) => app
                .ctl
                .workspace
                .slots
                .get(target.workspace_index)
                .map(|slot| &slot.data)
                .and_then(|workspace| workspace.subagents.iter().find(|agent| agent.id == *id))
                .and_then(|agent| agent.workflow_target.clone()),
            AgentSlotId::Main => None,
        };
        let stopped = app
            .ctl
            .agent_slot_manually_stopped(target.workspace_index, &target.slot);
        let owner = AgentMenuOwner::Slot(target.clone());
        let mut items = agent_controls(
            &owner,
            app,
            app.ctl
                .agent_slot_kind(target.workspace_index, &target.slot),
            stopped,
            app.ctl
                .agent_slot_effort(target.workspace_index, &target.slot)
                .as_deref(),
            app.ctl
                .agent_slot_fast_mode(target.workspace_index, &target.slot),
        );
        if workflow_target.is_none() {
            let spotlight_level = app
                .ctl
                .spotlight_agent_level(target.workspace_index, &target.slot);
            let mut spotlight_items = Vec::new();
            if spotlight_level.is_some() {
                spotlight_items.push(menu_queue(
                    tr("Remove registration"),
                    TuiAppAction::SetSpotlight {
                        index: target.workspace_index,
                        slot: target.slot.clone(),
                        level: None,
                    },
                ));
                spotlight_items.push(menu_separator());
            }
            for level in 1..=3 {
                spotlight_items.push(menu_queue(
                    &format!(
                        "{}Level {level}",
                        if spotlight_level == Some(level) {
                            "● "
                        } else {
                            ""
                        }
                    ),
                    TuiAppAction::SetSpotlight {
                        index: target.workspace_index,
                        slot: target.slot.clone(),
                        level: Some(level),
                    },
                ));
            }
            items.insert(
                1,
                menu_submenu(
                    tr("Spotlight registration"),
                    quick_icons::STAR,
                    spotlight_items,
                ),
            );
        }
        if let AgentSlotId::Subagent(id) = &target.slot {
            items.push(agent_text_menu(
                tr("Rename subagent..."),
                &owner,
                AgentTextField::Name,
                app,
            ));
            if let Some(workflow_target) = workflow_target.clone() {
                items.push(menu_confirm(
                    tr("Destroy Agent"),
                    tr("Destroy this Workflow Agent association?"),
                    TuiAppAction::DestroyWorkflowAgent {
                        index: target.workspace_index,
                        target: workflow_target,
                    },
                ));
            } else {
                items.push(menu_confirm(
                    tr("Close subagent"),
                    tr("Close and delete this subagent?"),
                    TuiAppAction::RemoveSubagent {
                        index: target.workspace_index,
                        id: id.clone(),
                    },
                ));
            }
        }
        if workflow_target.is_none()
            && let (Some(row_index), Some(column_index), Some(column_id)) = (
                context.row_index,
                context.column_index,
                context.column_id.as_deref(),
            )
        {
            items.push(menu_separator());
            let mut layout_items = Self::agent_layout_structure_items(
                app,
                target.workspace_index,
                row_index,
                column_index,
                column_id,
            );
            if let AgentSlotId::Subagent(id) = &target.slot {
                let move_items = Self::subagent_layout_move_items(app, &context, id);
                if !move_items.is_empty() {
                    layout_items.insert(
                        3,
                        menu_submenu(tr("Move agent"), quick_icons::MOVE, move_items),
                    );
                }
            }
            items.push(menu_submenu(
                tr("Layout"),
                quick_icons::LAYOUT,
                layout_items,
            ));
        }
        self.open_quick_actions(app, items);
    }

    /// 构造与 GUI 对齐的 Agent row/column 结构菜单。
    ///
    /// 适用场景：Agent tab 和 pane 空白处右键。示例：两列 -> 折叠其他列、等分列。
    fn agent_layout_structure_items(
        app: &WorkspaceApp,
        workspace_index: usize,
        row_index: usize,
        column_index: usize,
        column_id: &str,
    ) -> Vec<MenuItem> {
        let tr = |key| i18n::text(app.ctl.app_language, key);
        let mut items = vec![
            MenuItem {
                label: tr("Add agent tab...").to_string(),
                action: Some(MenuAction::Form(add_agent_form(
                    workspace_index,
                    AddAgentPlacement::ExistingColumn(column_id.to_string()),
                    app.ctl.default_agent_kind,
                    app,
                ))),
            },
            MenuItem {
                label: tr("Add row + agent...").to_string(),
                action: Some(MenuAction::Form(add_agent_form(
                    workspace_index,
                    AddAgentPlacement::NewRow(row_index),
                    app.ctl.default_agent_kind,
                    app,
                ))),
            },
            MenuItem {
                label: tr("Add column + agent...").to_string(),
                action: Some(MenuAction::Form(add_agent_form(
                    workspace_index,
                    AddAgentPlacement::NewColumn(row_index),
                    app.ctl.default_agent_kind,
                    app,
                ))),
            },
            menu_separator(),
            menu_queue(
                tr("Collapse column"),
                TuiAppAction::SetColumnCollapsed {
                    index: workspace_index,
                    row_index,
                    column_index,
                    collapsed: true,
                },
            ),
        ];
        let Some(workspace) = app
            .ctl
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.data)
        else {
            return items;
        };
        let column_count = workspace
            .agent_rows
            .get(row_index)
            .map(|row| row.columns.len())
            .unwrap_or_default();
        items.push(menu_queue(
            tr("Collapse other columns"),
            TuiAppAction::CollapseOtherColumns {
                index: workspace_index,
                row_index,
                column_index,
            },
        ));
        items.push(menu_queue(
            tr("Collapse row"),
            TuiAppAction::SetRowCollapsed {
                index: workspace_index,
                row_index,
                collapsed: true,
            },
        ));
        items.push(menu_queue(
            tr("Collapse other rows"),
            TuiAppAction::CollapseOtherRows {
                index: workspace_index,
                row_index,
            },
        ));
        if column_count > 1 {
            items.push(menu_queue(
                tr("Equalize columns"),
                TuiAppAction::EqualizeColumns {
                    index: workspace_index,
                    row_index,
                },
            ));
        }
        if workspace.agent_rows.len() > 1 {
            items.push(menu_queue(
                tr("Equalize rows"),
                TuiAppAction::EqualizeRows {
                    index: workspace_index,
                },
            ));
        }
        if row_index > 0 || column_index > 0 {
            items.push(menu_separator());
        }
        if row_index > 0 || column_index > 0 {
            items.push(menu_confirm(
                tr("Close column"),
                tr("Close this column and all subagents inside it?"),
                TuiAppAction::RemoveColumn {
                    index: workspace_index,
                    column_id: column_id.to_string(),
                },
            ));
        }
        if row_index > 0 {
            items.push(menu_confirm(
                tr("Close row"),
                tr("Close this row and all subagents inside it?"),
                TuiAppAction::RemoveRow {
                    index: workspace_index,
                    row_index,
                },
            ));
        }
        items
    }

    /// 构造 subagent 在现有 Agent grid 中可执行的移动菜单。
    ///
    /// 适用场景：subagent tab 的 Layout 子菜单。示例：中间 tab -> 左右和首尾均可移动。
    fn subagent_layout_move_items(
        app: &WorkspaceApp,
        context: &AgentMenuContext,
        id: &str,
    ) -> Vec<MenuItem> {
        let tr = |key| i18n::text(app.ctl.app_language, key);
        let (Some(row_index), Some(column_index), Some(column_id)) = (
            context.row_index,
            context.column_index,
            context.column_id.as_deref(),
        ) else {
            return Vec::new();
        };
        let Some(workspace) = app
            .ctl
            .workspace
            .slots
            .get(context.target.workspace_index)
            .map(|slot| &slot.data)
        else {
            return Vec::new();
        };
        let Some(column) = workspace
            .agent_rows
            .get(row_index)
            .and_then(|row| row.columns.get(column_index))
        else {
            return Vec::new();
        };
        let slot = data::AgentColumnSlot::Subagent(id.to_string());
        let Some(tab_index) = column.tabs.iter().position(|tab| tab == &slot) else {
            return Vec::new();
        };
        let index = context.target.workspace_index;
        let first_movable = usize::from(row_index == 0 && column_index == 0);
        let mut items = Vec::new();
        if tab_index > first_movable {
            items.push(menu_queue(
                tr("Move tab left"),
                TuiAppAction::MoveSubagentLeft {
                    index,
                    column_id: column_id.to_string(),
                    id: id.to_string(),
                },
            ));
            items.push(menu_queue(
                tr("Move tab to head"),
                TuiAppAction::MoveSubagentToHead {
                    index,
                    column_id: column_id.to_string(),
                    id: id.to_string(),
                },
            ));
        }
        if tab_index + 1 < column.tabs.len() {
            items.push(menu_queue(
                tr("Move tab right"),
                TuiAppAction::MoveSubagentRight {
                    index,
                    column_id: column_id.to_string(),
                    id: id.to_string(),
                },
            ));
            items.push(menu_queue(
                tr("Move tab to tail"),
                TuiAppAction::MoveSubagentToTail {
                    index,
                    column_id: column_id.to_string(),
                    id: id.to_string(),
                },
            ));
        }
        let column_count = workspace
            .agent_rows
            .get(row_index)
            .map(|row| row.columns.len())
            .unwrap_or_default();
        if column_index > 0 {
            items.push(menu_queue(
                tr("Move to left column"),
                TuiAppAction::MoveSubagentToAdjacentColumn {
                    index,
                    row_index,
                    column_index,
                    id: id.to_string(),
                    direction: -1,
                },
            ));
        }
        if column_index + 1 < column_count {
            items.push(menu_queue(
                tr("Move to right column"),
                TuiAppAction::MoveSubagentToAdjacentColumn {
                    index,
                    row_index,
                    column_index,
                    id: id.to_string(),
                    direction: 1,
                },
            ));
        }
        if row_index > 0 {
            items.push(menu_queue(
                tr("Move to upper row"),
                TuiAppAction::MoveSubagentToAdjacentRow {
                    index,
                    row_index,
                    column_index,
                    id: id.to_string(),
                    direction: -1,
                },
            ));
        }
        if row_index + 1 < workspace.agent_rows.len() {
            items.push(menu_queue(
                tr("Move to lower row"),
                TuiAppAction::MoveSubagentToAdjacentRow {
                    index,
                    row_index,
                    column_index,
                    id: id.to_string(),
                    direction: 1,
                },
            ));
        }
        let workspace_items = app
            .ctl
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .filter(|(target_index, _)| *target_index != index)
            .map(|(target_index, target)| {
                menu_queue(
                    &target.name,
                    TuiAppAction::MoveSubagentToWorkspace {
                        index,
                        id: id.to_string(),
                        target_index,
                    },
                )
            })
            .collect::<Vec<_>>();
        if !workspace_items.is_empty() {
            items.push(menu_submenu(
                tr("Move to workspace"),
                quick_icons::ADD_WORKSPACE,
                workspace_items,
            ));
        }
        items
    }

    /// Open Quick actions for a pane header, e.g. Add column targets the clicked column.
    fn open_pane_actions(&mut self, app: &mut WorkspaceApp, context: PaneMenuContext) {
        let items = Self::agent_layout_structure_items(
            app,
            context.workspace_index,
            context.row_index,
            context.column_index,
            &context.column_id,
        );
        self.open_quick_actions(app, items);
    }

    /// 打开番茄控制层。
    ///
    /// 适用场景：点击底栏番茄状态。示例：Work 24:00 -> 状态与操作面板。
    fn open_pomodoro_menu(&mut self, _x: u16, _y: u16, app: &mut WorkspaceApp) {
        app.open_tui_layer(TuiLayer::Pomodoro);
        self.dirty = true;
    }

    /// 安装一个右键菜单并选中首个可执行项。
    ///
    /// 适用场景：所有 context menu。示例：超出右边界 -> 左移。
    fn open_menu(&mut self, x: u16, y: u16, items: Vec<MenuItem>, app: &mut WorkspaceApp) {
        app.open_tui_layer(TuiLayer::Menu(ContextMenu::new(x, y, items)));
        self.dirty = true;
    }

    /// 处理右键菜单键盘输入。
    ///
    /// 适用场景：Up/Down/Left/Right/Enter/Esc。示例：Right -> 打开二级菜单。
    fn handle_menu_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        if let Some((id, LayerKind::Native)) = app.ctl.top_input_layer()
            && let Some(TuiLayer::Menu(menu)) = app.tui_layer_mut(id)
        {
            let menu = std::mem::replace(menu, ContextMenu::new(0, 0, Vec::new()));
            let result = menu.handle_key(&key, self.size);
            self.apply_menu_result(id, result, app);
        }
    }

    /// 应用菜单交互结果：保持打开、关闭一层或执行叶子项动作。
    fn apply_menu_result(
        &mut self,
        id: uiloop::OverlayId,
        result: termframe::widgets::MenuKey<MenuItem>,
        app: &mut WorkspaceApp,
    ) {
        use termframe::widgets::MenuKey;
        match result {
            MenuKey::Open(menu) | MenuKey::Closed(Some(menu)) => {
                if let Some(TuiLayer::Menu(current)) = app.tui_layer_mut(id) {
                    *current = menu;
                }
            }
            MenuKey::Closed(None) => {
                app.ctl.overlays.remove(id);
            }
            MenuKey::Activated(item) => {
                app.ctl.overlays.remove(id);
                if let Some(action) = item.action {
                    self.apply_menu_action(action, app);
                }
            }
        }
        self.dirty = true;
    }

    /// Execute the same leaf from either menu surface, e.g. open an Agent model form.
    fn apply_menu_action(&mut self, action: MenuAction, app: &mut WorkspaceApp) {
        match action {
            MenuAction::NmkGraph(path, action) => app.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::Nmk(RuntimeEvent::Canvas(path, action)),
            )),
            MenuAction::SetNmkMode(path, mode) => {
                self.apply_hit_action(HitAction::SetNmkMode(path, mode), 0, 0, app);
            }
            MenuAction::Queue(action) => {
                app.queue_frontend_event(AppEvent::TuiAction(action));
            }
            MenuAction::Form(form) => app.open_tui_layer(TuiLayer::Form(form)),
            MenuAction::Confirm { message, action } => {
                app.open_tui_layer(TuiLayer::Confirm(termframe::widgets::Confirm::new(
                    message, action,
                )));
            }
            MenuAction::SelectWorkflow(target) => {
                self.select_workflow_target(app, target);
            }
            MenuAction::CopyText(text) => {
                self.pending_clipboard_text = Some(text);
            }
            // Each surface decides how to present its own child menu.
            MenuAction::Submenu { .. } => {}
        }
    }

    /// 滚轮移动菜单选择。
    fn move_menu_selection(&mut self, forward: bool, app: &mut WorkspaceApp) {
        if let Some((id, LayerKind::Native)) = app.ctl.top_input_layer()
            && let Some(TuiLayer::Menu(menu)) = app.tui_layer_mut(id)
        {
            menu.move_selection(forward, self.size.1);
            self.dirty = true;
        }
    }

    /// Apply the front form's submission without replacing its instance on validation failure.
    /// Example: empty agent name -> keep the draft and display the error.
    fn finish_form_event(
        &mut self,
        id: uiloop::OverlayId,
        event: termframe::widgets::DialogEvent,
        app: &mut WorkspaceApp,
    ) {
        use termframe::widgets::DialogEvent;
        match event {
            DialogEvent::Submit => {
                let action = match app.tui_layer() {
                    Some(TuiLayer::Form(form)) => submit_form(form, app),
                    Some(TuiLayer::Confirm(confirm)) => Ok(confirm.action.clone()),
                    _ => return,
                };
                match action {
                    Ok(action) => {
                        app.ctl.overlays.remove(id);
                        app.close_quick_layers();
                        app.queue_frontend_event(AppEvent::TuiAction(action));
                    }
                    Err(error) => {
                        if let Some(TuiLayer::Form(form)) = app.tui_layer_mut(id) {
                            form.error = Some(error);
                        }
                    }
                }
            }
            DialogEvent::Cancel => {
                app.ctl.overlays.remove(id);
            }
            DialogEvent::None => {}
        }
        self.dirty = true;
    }

    /// Finish an NMK settings key or click: save, close, or open its dropdown or column form.
    fn finish_nmk_settings(
        &mut self,
        id: uiloop::OverlayId,
        outcome: nmk_settings::Outcome,
        app: &mut WorkspaceApp,
    ) {
        use nmk_settings::Outcome;
        match outcome {
            Outcome::None => {}
            Outcome::Cancel => {
                app.ctl.overlays.remove(id);
            }
            Outcome::Open(layer) => app.open_tui_layer(*layer),
            Outcome::Submit => {
                let language = app.ctl.app_language;
                if let Some(TuiLayer::NmkSettings(table)) = app.tui_layer_mut(id)
                    && let Some(action) = table.submit(language)
                {
                    app.ctl.overlays.remove(id);
                    app.close_quick_layers();
                    app.queue_frontend_event(AppEvent::TuiAction(action));
                }
            }
        }
        self.dirty = true;
    }

    /// Route a key into the top native terminal dialog, e.g. Escape dismisses just its instance.
    fn handle_overlay_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        let Some((id, LayerKind::Native)) = app.ctl.top_input_layer() else {
            return;
        };
        let language = app.ctl.app_language;
        let Some(layer) = app.tui_layer_mut(id) else {
            return;
        };
        let markdown_decision = match layer {
            TuiLayer::Form(form) => {
                let kind_before = add_agent_form_kind(form);
                let event = form.handle_key(&key);
                refresh_agent_provider_field(app, id, kind_before);
                self.finish_form_event(id, event, app);
                return;
            }
            TuiLayer::Confirm(confirm) => {
                let event = confirm.handle_key(&key);
                self.finish_form_event(id, event, app);
                return;
            }
            TuiLayer::NmkSettings(table) => {
                let outcome = table.key(&key, id, self.size, language);
                self.finish_nmk_settings(id, outcome, app);
                return;
            }
            TuiLayer::MarkdownUnsaved { pending, x, y } => match key.code {
                KeyCode::Char('s' | 'S') => Some((true, (**pending).clone(), *x, *y)),
                KeyCode::Char('d' | 'D') => Some((false, (**pending).clone(), *x, *y)),
                KeyCode::Esc | KeyCode::Char('c' | 'C') => None,
                _ => return,
            },
            _ => return,
        };
        app.ctl.overlays.remove(id);
        if let Some((save, pending, x, y)) = markdown_decision {
            if save {
                self.save_dirty_workbenches(app);
                self.pending_markdown_navigation = Some(PendingMarkdownNavigation {
                    action: pending,
                    x,
                    y,
                });
            } else {
                self.discard_dirty_workbenches();
                self.apply_hit_action(pending, x, y, app);
            }
        }
        self.dirty = true;
    }

    /// 构建并差量写出完整字符界面。
    ///
    /// 适用场景：dirty 且到达 FPS 时间片。示例：只写变化行。
    fn draw(&mut self, stdout: &mut Stdout, app: &mut WorkspaceApp) -> Result<()> {
        let started = Instant::now();
        self.hit_regions.clear();
        for item in self.markdown_workbenches.items.values_mut() {
            item.charts.begin_frame();
        }
        self.panel_view.begin_frame();
        self.splitter_regions.clear();
        self.cursor_position = None;
        // 复用上上帧的内存：Renderer 提交时与 self.frame 交换。
        let mut frame = std::mem::take(&mut self.frame);
        frame.reset(self.size);
        if self.size.0 < TUI_MIN_WIDTH || self.size.1 < TUI_MIN_HEIGHT {
            set_base_text(
                &mut frame,
                0,
                0,
                &format!(
                    "Terminal too small: {}x{} (need at least {}x{})",
                    self.size.0, self.size.1, TUI_MIN_WIDTH, TUI_MIN_HEIGHT
                ),
                self.size.0,
            );
        } else {
            match app.tui_page() {
                Page::Agents => {
                    self.draw_chrome(&mut frame, app);
                    if app.tui_nmk_active() {
                        let sidebar = self.workspace_sidebar_width(app);
                        let start = sidebar + u16::from(sidebar > 0);
                        let area = TuiRect::new(
                            start,
                            0,
                            self.size.0.saturating_sub(start),
                            self.size.1.saturating_sub(1),
                        );
                        self.cursor_position = self.nmk.draw(
                            &mut frame,
                            area,
                            app,
                            self.terminal_output_notify.as_ref(),
                            self.busy_frame,
                        );
                        draw_markdown_workbench(
                            app.ctl.app_language,
                            &mut self.markdown_workbenches,
                            "nmk-step",
                            &mut frame,
                            self.nmk.markdown_area(),
                            &mut self.hit_regions,
                            &app.ctl.local_images,
                        );
                    } else {
                        self.draw_panes(&mut frame, app);
                    }
                }
                Page::Workflow => {
                    column_browser::draw_workflow_columns(
                        app.ctl.app_language,
                        &mut self.workflow_browser,
                        &mut self.markdown_workbenches,
                        &mut frame,
                        self.size,
                        app.ctl
                            .workspace
                            .slots
                            .get(app.ctl.active_workspace())
                            .map(|slot| &slot.workflow),
                        app.ctl
                            .workspace
                            .slots
                            .get(app.ctl.active_workspace())
                            .map(|slot| &slot.data),
                        &mut self.hit_regions,
                        &app.ctl.local_images,
                    );
                    if !self.visible_panes.is_empty() {
                        self.draw_panes(&mut frame, app);
                    }
                    self.draw_auxiliary_bottom(&mut frame, app);
                }
                Page::Directory => {
                    column_browser::draw_directory_columns(
                        app.ctl.app_language,
                        &mut self.directory_browser,
                        &mut self.markdown_workbenches,
                        &mut frame,
                        self.size,
                        app.ctl.active_workspace_id(),
                        app.ctl
                            .workspace
                            .slots
                            .get(app.ctl.active_workspace())
                            .map(|slot| &slot.data),
                        app.ctl
                            .workspace
                            .slots
                            .get(app.ctl.active_workspace())
                            .map(|slot| &slot.document),
                        &mut self.hit_regions,
                        &app.ctl.local_images,
                    );
                    self.draw_auxiliary_bottom(&mut frame, app);
                }
                Page::Terminal => {
                    self.draw_workspace_terminal(&mut frame);
                    self.draw_auxiliary_bottom(&mut frame, app);
                }
                Page::Helix => {
                    self.draw_helix_terminal(&mut frame);
                    self.draw_auxiliary_bottom(&mut frame, app);
                }
            }
            self.draw_live_panel(&mut frame, app);
            self.draw_layer(&mut frame, app);
        }
        let cursor = app
            .ctl
            .top_input_layer()
            .is_none()
            .then_some(self.cursor_position)
            .flatten();
        if let Some(text) = self.pending_clipboard_text.take() {
            queue!(stdout, Print(termframe::input::osc52_copy(&text)))?;
        }
        let built = Instant::now();
        let stats = self.renderer.present(stdout, &mut frame, cursor)?;
        self.frame = frame;
        crate::workspace::perf_log::count("tui.frame");
        crate::workspace::perf_log::add("tui.frame.bytes", stats.bytes as u64);
        crate::workspace::perf_log::duration_us("tui.frame.build_us", built - started);
        crate::workspace::perf_log::duration_us("tui.frame.encode_us", stats.encode_time);
        crate::workspace::perf_log::duration_us("tui.frame.write_us", stats.write_time);
        self.dirty = false;
        Ok(())
    }

    /// Report whether the current workspace can display a rail, e.g. a lone NMK canvas cannot.
    fn workspace_sidebar_available(app: &WorkspaceApp) -> bool {
        !app.tui_nmk_active() || app.ctl.workspace.slots.len() != 1
    }

    /// Allocate the rail when visible, e.g. collapsing it returns its columns to the Agent view.
    fn workspace_sidebar_width(&self, app: &WorkspaceApp) -> u16 {
        if Self::workspace_sidebar_available(app) {
            sidebar_width(self.size.0, self.sidebar_collapsed)
        } else {
            0
        }
    }

    /// 绘制左侧列表、顶栏分隔和底部状态栏。
    ///
    /// 适用场景：每次实际 frame。示例：spotlight 列表按已有排序展示。
    fn draw_chrome(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        let (width, height) = self.size;
        let sidebar = self.workspace_sidebar_width(app);
        if !self.sidebar_collapsed && app.ctl.router.current().spotlight {
            let exit_label = i18n::text(app.ctl.app_language, "[Exit]");
            let rank_label = if app.ctl.spotlight_rank_mode {
                i18n::text(app.ctl.app_language, "[x] Rank")
            } else {
                i18n::text(app.ctl.app_language, "[ ] Rank")
            };
            styled_overlay_text(frame, 0, 0, exit_label, (15, 23, 42), (250, 204, 21), true);
            styled_overlay_text(
                frame,
                0,
                display_width(exit_label) as u16 + 1,
                rank_label,
                if app.ctl.spotlight_rank_mode {
                    (255, 255, 255)
                } else {
                    (148, 163, 184)
                },
                if app.ctl.spotlight_rank_mode {
                    (37, 99, 235)
                } else {
                    (11, 16, 22)
                },
                true,
            );
            self.hit_regions.push(HitRegion {
                rect: TuiRect {
                    x: 0,
                    y: 0,
                    width: display_width(exit_label) as u16,
                    height: 1,
                },
                left: Some(HitAction::ToggleSpotlight),
                right: None,
            });
            self.hit_regions.push(HitRegion {
                rect: TuiRect {
                    x: display_width(exit_label) as u16 + 1,
                    y: 0,
                    width: display_width(rank_label) as u16,
                    height: 1,
                },
                left: Some(HitAction::ToggleSpotlightRankMode),
                right: None,
            });
        }
        if sidebar > 0 {
            for y in 0..height.saturating_sub(1) {
                put_char(frame, y, sidebar, '│');
            }
        }

        let list_start = u16::from(app.ctl.router.current().spotlight && !self.sidebar_collapsed);
        let available = usize::from(height.saturating_sub(1).saturating_sub(list_start));
        if sidebar == 0 {
            self.sidebar_scroll = 0;
        } else if app.ctl.router.current().spotlight {
            let entries = app.ctl.spotlight_agents();
            self.sidebar_scroll = self
                .sidebar_scroll
                .min(entries.len().saturating_sub(available.max(1)));
            for (screen_index, entry) in entries
                .iter()
                .skip(self.sidebar_scroll)
                .take(available)
                .enumerate()
            {
                let y = list_start + screen_index as u16;
                let target = AgentTarget {
                    workspace_index: entry.workspace_index,
                    slot: entry.slot.clone(),
                };
                let selected = self.focused_target.as_ref() == Some(&target);
                let status = status_marker(entry.activity, entry.manually_stopped, self.busy_frame);
                let prefix = if selected { "›" } else { " " };
                draw_navigation_row(
                    frame,
                    y,
                    sidebar,
                    &format!(
                        "{prefix}{status} {} · {}",
                        entry.title, entry.workspace_name
                    ),
                    entry.activity,
                    entry.manually_stopped,
                    selected,
                    self.busy_frame,
                );
                let context = AgentMenuContext {
                    target: target.clone(),
                    row_index: None,
                    column_index: None,
                    column_id: None,
                };
                self.hit_regions.push(HitRegion {
                    rect: TuiRect {
                        x: 0,
                        y,
                        width: sidebar,
                        height: 1,
                    },
                    left: Some(HitAction::SelectAgent {
                        target,
                        row_index: 0,
                        column_index: 0,
                    }),
                    right: Some(HitAction::AgentMenu(context)),
                });
            }
        } else {
            let indices = app
                .ctl
                .workspace
                .slots
                .iter()
                .map(|slot| &slot.data)
                .enumerate()
                .filter_map(|(index, workspace)| {
                    (!app.ctl.focus_filter_enabled || workspace.focused).then_some(index)
                })
                .collect::<Vec<_>>();
            self.sidebar_scroll = self
                .sidebar_scroll
                .min(indices.len().saturating_sub(available.max(1)));
            for (screen_index, index) in indices
                .iter()
                .skip(self.sidebar_scroll)
                .take(available)
                .enumerate()
            {
                let workspace = &app.ctl.workspace.slots[*index].data;
                let y = list_start + screen_index as u16;
                let selected = *index == app.ctl.active_workspace();
                let prefix = if selected { "›" } else { " " };
                let activity = super::app_chrome::workspace_effective_activity(workspace);
                // Held NMK work after the name, e.g. "demo Blocked 2".
                let held = if workspace.nmk.mode.is_nmk() {
                    gsdv_core::nmk_replies::block_count(&workspace.nmk)
                } else {
                    0
                };
                let blocked = if held > 0 {
                    format!(
                        " {} {held}",
                        gsdv_core::i18n::text(app.ctl.app_language, "Blocked")
                    )
                } else {
                    String::new()
                };
                draw_navigation_row(
                    frame,
                    y,
                    sidebar,
                    &format!(
                        "{prefix}{} {}{blocked}{}",
                        status_marker(activity, false, self.busy_frame),
                        workspace.name,
                        if workspace.focused { " ★" } else { "" }
                    ),
                    activity,
                    false,
                    selected,
                    self.busy_frame,
                );
                self.hit_regions.push(HitRegion {
                    rect: TuiRect {
                        x: 0,
                        y,
                        width: sidebar,
                        height: 1,
                    },
                    left: Some(HitAction::SelectWorkspace(*index)),
                    right: Some(HitAction::WorkspaceMenu(*index)),
                });
            }
        }

        let bottom = height.saturating_sub(1);
        let pomodoro = pomodoro_status(app);
        let pomodoro_width = display_width(&pomodoro).min(26) as u16;
        let pomodoro_x = width.saturating_sub(pomodoro_width.saturating_add(10));
        let pomodoro_warning = app.ctl.runtime_settings.pomodoro_enabled
            && app.ctl.pomodoro.phase == PomodoroPhase::Working
            && pomodoro_work_progress(&app.ctl.runtime_settings, app.ctl.pomodoro.phase_started_at)
                >= pomodoro_warning_progress(&app.ctl.runtime_settings);
        if pomodoro_x > 0 {
            set_base_text(
                frame,
                bottom,
                pomodoro_x,
                &" ".repeat(pomodoro_width as usize),
                pomodoro_width,
            );
            styled_overlay_text(
                frame,
                bottom,
                pomodoro_x,
                &pomodoro,
                if pomodoro_warning {
                    (250, 204, 21)
                } else if app.ctl.runtime_settings.pomodoro_enabled {
                    (45, 212, 191)
                } else {
                    (148, 163, 184)
                },
                (11, 16, 22),
                app.ctl.runtime_settings.pomodoro_enabled,
            );
            self.hit_regions.push(HitRegion {
                rect: TuiRect {
                    x: pomodoro_x,
                    y: bottom,
                    width: pomodoro_width,
                    height: 1,
                },
                left: Some(HitAction::PomodoroMenu),
                right: Some(HitAction::PomodoroMenu),
            });
        }
        if self.nmk.terminal_selected(app) {
            let label = match app.ctl.app_language {
                AppLanguage::English => "[F7 Close]",
                AppLanguage::Chinese => "[F7 关闭]",
                AppLanguage::Japanese => "[F7 閉じる]",
            };
            let span = display_width(label) as u16;
            let x = width.saturating_sub(span);
            styled_overlay_text(frame, bottom, x, label, (34, 211, 238), (15, 23, 42), true);
            self.hit_regions.push(HitRegion {
                rect: TuiRect::new(x, bottom, span, 1),
                left: Some(HitAction::CloseNmkTerminal),
                right: None,
            });
        } else {
            set_base_text(frame, bottom, width.saturating_sub(9), "[Ctrl+Q]", 8);
        }
    }

    /// 绘制 Workflow 与 Terminal 共用的无标题底栏。
    ///
    /// 适用场景：辅助视图返回或互相切换。示例：Workflow -> Terminal。
    fn draw_auxiliary_bottom(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        let bottom = self.size.1.saturating_sub(1);
        let x = 0;
        let workspace_name = app
            .ctl
            .workspace
            .slots
            .get(app.ctl.active_workspace())
            .map(|slot| &slot.data)
            .map(|workspace| workspace.name.as_str())
            .unwrap_or("workspace");
        let available = self.size.0.saturating_sub(x).saturating_sub(10);
        styled_overlay_text(
            frame,
            bottom,
            x,
            &clip_text(workspace_name, available),
            (148, 163, 184),
            (11, 16, 22),
            false,
        );
        set_base_text(frame, bottom, self.size.0.saturating_sub(9), "[Ctrl+Q]", 8);
    }

    /// 绘制当前 workspace terminal 的完整字符视口。
    ///
    /// 适用场景：Terminal 一级视图，不添加额外标题行。示例：shell 占满底栏以上区域。
    fn draw_workspace_terminal(&mut self, frame: &mut [RenderLine]) {
        let rect = TuiRect {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1.saturating_sub(1),
        };
        let Some(cache) = self.workspace_terminal.as_mut() else {
            set_base_text(frame, 0, 0, "Starting workspace terminal...", rect.width);
            return;
        };
        let scroll_offset = cache.scroll_offset.min(cache.frame.max_scroll_offset);
        if scroll_offset != cache.scroll_offset {
            cache.scroll_offset = scroll_offset;
            cache.frame = cache.source.view(scroll_offset);
        }
        draw_terminal_tui_frame(frame, rect, &cache.frame, None);
        self.cursor_position = terminal_tui_cursor_position(rect, &cache.frame);
    }

    /// 绘制当前 workspace Helix 的完整字符视口。
    ///
    /// 适用场景：Helix 一级视图。示例：编辑器占满底栏以上区域。
    fn draw_helix_terminal(&mut self, frame: &mut [RenderLine]) {
        let rect = TuiRect {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1.saturating_sub(1),
        };
        let Some(cache) = self.helix_terminal.as_mut() else {
            set_base_text(frame, 0, 0, "Starting Helix...", rect.width);
            return;
        };
        let scroll_offset = cache.scroll_offset.min(cache.frame.max_scroll_offset);
        if scroll_offset != cache.scroll_offset {
            cache.scroll_offset = scroll_offset;
            cache.frame = cache.source.view(scroll_offset);
        }
        draw_terminal_tui_frame(frame, rect, &cache.frame, None);
        self.cursor_position = terminal_tui_cursor_position(rect, &cache.frame);
    }

    /// 绘制折叠 row/column 的固定恢复入口。
    ///
    /// 适用场景：Layout 菜单折叠布局项后仍可单独展开。示例：点击 `[v]` -> 展开对应 row。
    fn draw_layout_restore_regions(&mut self, frame: &mut [RenderLine]) {
        for region in self.layout_restore_regions.clone() {
            let label = match region.target {
                LayoutRestoreTarget::Row { .. } => "[v]",
                LayoutRestoreTarget::Column { .. } => "[>]",
            };
            for y in region.rect.y..region.rect.y.saturating_add(region.rect.height) {
                styled_overlay_text(
                    frame,
                    y,
                    region.rect.x,
                    &" ".repeat(usize::from(region.rect.width)),
                    (34, 211, 238),
                    (15, 23, 42),
                    false,
                );
            }
            styled_overlay_text(
                frame,
                region.rect.y,
                region.rect.x,
                &clip_text(label, region.rect.width),
                (34, 211, 238),
                (15, 23, 42),
                true,
            );
            let action = match region.target {
                LayoutRestoreTarget::Row {
                    workspace_index,
                    row_index,
                } => HitAction::ExpandAgentRow {
                    workspace_index,
                    row_index,
                },
                LayoutRestoreTarget::Column {
                    workspace_index,
                    row_index,
                    column_index,
                } => HitAction::ExpandAgentColumn {
                    workspace_index,
                    row_index,
                    column_index,
                },
            };
            self.hit_regions.push(HitRegion {
                rect: region.rect,
                left: Some(action),
                right: None,
            });
        }
    }

    /// 绘制所有可见 row/col pane、tab header 和 terminal 内容。
    ///
    /// 适用场景：普通多 Agent 或专注单 Agent。示例：两个 columns 同时显示。
    fn draw_panes(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        self.draw_layout_restore_regions(frame);
        let focused_color = self.focused_pane_border_color(app);
        let sidebar = sidebar_width(self.size.0, self.sidebar_collapsed);
        let content_x = sidebar.saturating_add(u16::from(sidebar > 0));
        for pane in self.visible_panes.clone() {
            if pane.rect.width == 0 || pane.rect.height == 0 {
                continue;
            }
            let focused = self.pane_is_focused(app, &pane);
            if focused && sidebar > 0 && pane.rect.x == content_x {
                for y in pane.rect.y..pane.rect.y.saturating_add(pane.rect.height) {
                    styled_overlay_text(frame, y, sidebar, "│", focused_color, (11, 16, 22), true);
                }
            }
            let header = pane.rect.y;
            let mut x = pane.rect.x;
            let tabs = if pane.tabs.is_empty() {
                vec![pane.target.slot.clone()]
            } else {
                pane.tabs.clone()
            };
            for slot in tabs {
                let target = AgentTarget {
                    workspace_index: pane.target.workspace_index,
                    slot: slot.clone(),
                };
                let label = agent_title(app, &target);
                let active = target == pane.target;
                let stopped = app
                    .ctl
                    .agent_slot_manually_stopped(target.workspace_index, &target.slot);
                let activity = app
                    .ctl
                    .agent_slot_activity(target.workspace_index, &target.slot);
                let star = if app
                    .ctl
                    .spotlight_agent_level(target.workspace_index, &target.slot)
                    .is_some()
                {
                    "★"
                } else {
                    ""
                };
                let text = format!(
                    " {} {}{} ",
                    status_marker(activity, stopped, self.busy_frame),
                    label,
                    if star.is_empty() {
                        String::new()
                    } else {
                        format!(" {star}")
                    }
                );
                let tab_width = display_width(&text).min(24) as u16;
                if x.saturating_add(tab_width) > pane.rect.x.saturating_add(pane.rect.width) {
                    break;
                }
                draw_agent_tab(
                    frame,
                    header,
                    x,
                    tab_width,
                    &text,
                    activity,
                    stopped,
                    active,
                    self.busy_frame,
                );
                let context = AgentMenuContext {
                    target: target.clone(),
                    row_index: Some(pane.row_index),
                    column_index: Some(pane.column_index),
                    column_id: Some(pane.column_id.clone()),
                };
                self.hit_regions.push(HitRegion {
                    rect: TuiRect {
                        x,
                        y: header,
                        width: tab_width,
                        height: 1,
                    },
                    left: Some(HitAction::SelectAgent {
                        target,
                        row_index: pane.row_index,
                        column_index: pane.column_index,
                    }),
                    right: Some(HitAction::AgentMenu(context)),
                });
                x = x.saturating_add(tab_width);
            }
            let header_end = pane.rect.x.saturating_add(pane.rect.width);
            if x < header_end {
                self.hit_regions.push(HitRegion {
                    rect: TuiRect {
                        x,
                        y: header,
                        width: header_end.saturating_sub(x),
                        height: 1,
                    },
                    left: Some(HitAction::SelectAgent {
                        target: pane.target.clone(),
                        row_index: pane.row_index,
                        column_index: pane.column_index,
                    }),
                    right: Some(if pane.column_id == "workflow-agent" {
                        HitAction::AgentMenu(AgentMenuContext {
                            target: pane.target.clone(),
                            row_index: None,
                            column_index: None,
                            column_id: None,
                        })
                    } else {
                        HitAction::PaneMenu(PaneMenuContext {
                            workspace_index: pane.target.workspace_index,
                            row_index: pane.row_index,
                            column_index: pane.column_index,
                            column_id: pane.column_id.clone(),
                        })
                    }),
                });
            }
            let body = pane_body_rect(&pane);
            let underline = self
                .output_hover
                .as_ref()
                .filter(|hover| hover.target == pane.target)
                .map(|hover| (hover.row, hover.start_column, hover.end_column));
            self.hit_regions.push(HitRegion {
                rect: body,
                left: Some(HitAction::SelectAgent {
                    target: pane.target.clone(),
                    row_index: pane.row_index,
                    column_index: pane.column_index,
                }),
                right: Some(HitAction::AgentMenu(AgentMenuContext {
                    target: pane.target.clone(),
                    row_index: Some(pane.row_index),
                    column_index: Some(pane.column_index),
                    column_id: Some(pane.column_id.clone()),
                })),
            });
            if app
                .ctl
                .agent_slot_manually_stopped(pane.target.workspace_index, &pane.target.slot)
            {
                set_base_text(
                    frame,
                    body.y,
                    body.x,
                    "Agent stopped · right-click to start",
                    body.width,
                );
                continue;
            }
            if let Some(error) = app
                .ctl
                .workspace
                .slots
                .get(pane.target.workspace_index)
                .map(|slot| &slot.terminals)
                .and_then(|hosts| hosts.agents.get(&pane.target.slot))
                .and_then(|slot| slot.error.as_deref())
            {
                set_base_text(
                    frame,
                    body.y,
                    body.x,
                    &format!("Agent error: {error}"),
                    body.width,
                );
                continue;
            }
            let Some(cache) = self.panes.get_mut(&pane.target) else {
                set_base_text(
                    frame,
                    body.y,
                    body.x,
                    i18n::text(app.ctl.app_language, "Starting Agent..."),
                    body.width,
                );
                continue;
            };
            let scroll_offset = cache.scroll_offset.min(cache.frame.max_scroll_offset);
            if scroll_offset != cache.scroll_offset {
                cache.scroll_offset = scroll_offset;
                cache.frame = cache.source.view(scroll_offset);
            }
            draw_terminal_tui_frame(frame, body, &cache.frame, underline);
            if focused {
                self.cursor_position = terminal_tui_cursor_position(body, &cache.frame);
            }
        }
        self.draw_splitters(frame, app);
    }

    /// 绘制 row/column splitter，并生成高优先级鼠标拖动命中区。
    ///
    /// 适用场景：普通多 pane 布局。示例：两列之间显示青色竖线并可左右拖动。
    fn draw_splitters(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        if app.ctl.router.current().spotlight || self.visible_panes.len() < 2 {
            return;
        }
        let workspace_index = app.ctl.active_workspace();
        let focused_color = self.focused_pane_border_color(app);
        let mut rows = BTreeMap::<usize, Vec<PaneLayout>>::new();
        for pane in self.visible_panes.clone() {
            rows.entry(pane.row_index).or_default().push(pane);
        }

        for panes in rows.values_mut() {
            panes.sort_by_key(|pane| pane.rect.x);
            let content_width = panes.iter().map(|pane| pane.rect.width).sum::<u16>();
            for pair in panes.windows(2) {
                let left = &pair[0];
                let right = &pair[1];
                let x = left.rect.x.saturating_add(left.rect.width);
                // 中间夹着折叠列时两列并不相邻：恢复条不能被分隔条覆盖。
                if right.column_index != left.column_index + 1
                    || right.rect.x != x.saturating_add(TUI_SPLITTER_SIZE)
                {
                    continue;
                }
                let target = SplitterTarget::Columns {
                    workspace_index,
                    row_index: left.row_index,
                    left_index: left.column_index,
                    right_index: right.column_index,
                    content_width,
                };
                let highlighted = self.splitter_hover.as_ref() == Some(&target)
                    || self
                        .splitter_drag
                        .as_ref()
                        .is_some_and(|drag| drag.target == target);
                let focus_touches =
                    self.pane_is_focused(app, left) || self.pane_is_focused(app, right);
                for y in left.rect.y..left.rect.y.saturating_add(left.rect.height) {
                    let pointer = self.splitter_hover.as_ref() == Some(&target)
                        && self
                            .splitter_hover_position
                            .is_some_and(|(hover_x, hover_y)| hover_x == x && hover_y == y);
                    styled_overlay_text(
                        frame,
                        y,
                        x,
                        if pointer {
                            "↔"
                        } else if highlighted {
                            "┃"
                        } else {
                            "│"
                        },
                        if highlighted {
                            (147, 197, 253)
                        } else if focus_touches {
                            focused_color
                        } else {
                            (51, 65, 85)
                        },
                        if highlighted {
                            (23, 44, 74)
                        } else {
                            (11, 16, 22)
                        },
                        highlighted,
                    );
                }
                self.splitter_regions.push(SplitterRegion {
                    rect: TuiRect {
                        x,
                        y: left.rect.y,
                        width: TUI_SPLITTER_SIZE,
                        height: left.rect.height,
                    },
                    target,
                });
            }
        }

        let mut row_bounds = rows
            .iter()
            .filter_map(|(row_index, panes)| {
                let first = panes.first()?;
                Some((*row_index, first.rect.y, first.rect.height))
            })
            .collect::<Vec<_>>();
        row_bounds.sort_by_key(|(_, y, _)| *y);
        let content_height = row_bounds.iter().map(|(_, _, height)| *height).sum::<u16>();
        let body_x = self
            .visible_panes
            .iter()
            .map(|pane| pane.rect.x)
            .min()
            .unwrap_or_default();
        let body_right = self
            .visible_panes
            .iter()
            .map(|pane| pane.rect.x.saturating_add(pane.rect.width))
            .max()
            .unwrap_or(body_x);
        for pair in row_bounds.windows(2) {
            let (top_index, top_y, top_height) = pair[0];
            let (bottom_index, bottom_y, _) = pair[1];
            let y = top_y.saturating_add(top_height);
            // 中间夹着折叠行时两行并不相邻：折叠行恢复条高度恰好等于分隔条，不能被覆盖。
            if bottom_index != top_index + 1 || bottom_y != y.saturating_add(TUI_SPLITTER_SIZE) {
                continue;
            }
            let width = body_right.saturating_sub(body_x);
            let target = SplitterTarget::Rows {
                workspace_index,
                top_index,
                bottom_index,
                content_height,
            };
            let highlighted = self.splitter_hover.as_ref() == Some(&target)
                || self
                    .splitter_drag
                    .as_ref()
                    .is_some_and(|drag| drag.target == target);
            let top_panes = rows.get(&top_index).cloned().unwrap_or_default();
            let bottom_panes = rows.get(&bottom_index).cloned().unwrap_or_default();
            for x in body_x..body_right {
                let pointer = self.splitter_hover.as_ref() == Some(&target)
                    && self
                        .splitter_hover_position
                        .is_some_and(|(hover_x, hover_y)| hover_x == x && hover_y == y);
                let intersection =
                    top_panes
                        .windows(2)
                        .chain(bottom_panes.windows(2))
                        .any(|pair| {
                            pair[0].rect.x.saturating_add(pair[0].rect.width) == x
                                && pair[1].rect.x == x.saturating_add(TUI_SPLITTER_SIZE)
                        });
                // 横向共享边界必须按字符判断相邻 cell，避免不等宽 rows 把整条线误染成焦点色。
                let focus_touches = top_panes.iter().chain(&bottom_panes).any(|pane| {
                    self.pane_is_focused(app, pane)
                        && x >= pane.rect.x
                        && x < pane.rect.x.saturating_add(pane.rect.width)
                });
                styled_overlay_text(
                    frame,
                    y,
                    x,
                    if pointer {
                        "↕"
                    } else if highlighted {
                        "━"
                    } else if intersection {
                        "┼"
                    } else {
                        "─"
                    },
                    if highlighted {
                        (147, 197, 253)
                    } else if focus_touches {
                        focused_color
                    } else {
                        (51, 65, 85)
                    },
                    if highlighted {
                        (23, 44, 74)
                    } else {
                        (11, 16, 22)
                    },
                    highlighted || focus_touches,
                );
            }
            self.splitter_regions.push(SplitterRegion {
                rect: TuiRect {
                    x: body_x,
                    y,
                    width,
                    height: TUI_SPLITTER_SIZE,
                },
                target,
            });
        }
    }

    /// Paint terminal-visible instances bottom to top, e.g. leave the current form behind the gallery.
    fn draw_layer(&mut self, frame: &mut [RenderLine], app: &mut WorkspaceApp) {
        let layers: Vec<_> = app.ctl.input_layers_in_scope().collect();
        for (id, kind) in layers {
            self.hit_regions.clear();
            match kind {
                LayerKind::ImageGallery => {
                    self.draw_image_gallery(frame, app);
                    continue;
                }
                LayerKind::Pomodoro => {
                    draw_pomodoro_rest_screen(frame, self.size, app);
                    continue;
                }
                LayerKind::LivePanel => {
                    self.draw_live_panel_modal(frame, app);
                    continue;
                }
                _ => {}
            }
            let language = app.ctl.app_language;
            let tr = |key| i18n::text(language, key);
            let Some(layer) = app.tui_layer_mut(id) else {
                continue;
            };
            match layer {
                TuiLayer::Quick(actions) => actions.draw(frame, self.size),
                TuiLayer::DirectoryPicker(picker) => picker.draw(frame, self.size, language),
                TuiLayer::Menu(menu) => {
                    menu.draw(frame, self.size, &termframe::widgets::MenuTheme::default());
                }
                TuiLayer::Confirm(confirm) => {
                    confirm.draw_localized(
                        frame,
                        self.size,
                        termframe::widgets::dialog::DIALOG_STYLE,
                        tr("Confirm"),
                        tr("[Confirm]"),
                        tr("[Cancel]"),
                    );
                }
                TuiLayer::Form(form) => {
                    form.draw_localized(
                        frame,
                        self.size,
                        termframe::widgets::dialog::DIALOG_STYLE,
                        tr("[Submit]"),
                        tr("[Cancel]"),
                        tr(form_hint(&form.fields)),
                    );
                }
                TuiLayer::NmkSettings(table) => table.draw(language, frame, self.size),
                TuiLayer::Pomodoro => draw_pomodoro_panel(frame, self.size, app),
                TuiLayer::MarkdownUnsaved { .. } => {
                    let width = 52_u16.min(self.size.0.saturating_sub(4));
                    let x = self.size.0.saturating_sub(width) / 2;
                    let y = self.size.1.saturating_sub(6) / 2;
                    draw_box(frame, x, y, width, 6, tr("Unsaved Markdown"));
                    overlay_text(frame, y + 2, x + 2, tr("Save changes before switching?"));
                    overlay_text(frame, y + 4, x + 2, tr("[Save]"));
                    overlay_text(frame, y + 4, x + 10, tr("[Discard]"));
                    overlay_text(frame, y + 4, x + 21, tr("[Cancel]"));
                }
            }
        }
    }

    /// 绘制 TUI 顶层图片画廊。
    ///
    /// 适用场景：socket 连续推图。示例：保持当前图并显示新图计数。
    fn draw_image_gallery(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        let Some((id, gallery)) = app.ctl.image_gallery() else {
            return;
        };
        let width = self.size.0.saturating_sub(4).max(24);
        let height = self.size.1.saturating_sub(4).max(10);
        let x = self.size.0.saturating_sub(width) / 2;
        let y = self.size.1.saturating_sub(height) / 2;
        draw_box(
            frame,
            x,
            y,
            width,
            height,
            i18n::text(app.ctl.app_language, "Image Gallery"),
        );
        let controls = format!(
            "[<]  {}/{}  [>]  [Close]{}",
            gallery.current.saturating_add(1),
            gallery.paths.len(),
            if gallery.unseen > 0 {
                format!("  +{} new", gallery.unseen)
            } else {
                String::new()
            }
        );
        overlay_text(frame, y + 1, x + 2, &clip_text(&controls, width - 4));
        self.hit_regions.push(HitRegion {
            rect: TuiRect {
                x: x + 2,
                y: y + 1,
                width: 3,
                height: 1,
            },
            left: Some(HitAction::GalleryMove(id, -1)),
            right: None,
        });
        self.hit_regions.push(HitRegion {
            rect: TuiRect {
                x: x + 12,
                y: y + 1,
                width: 3,
                height: 1,
            },
            left: Some(HitAction::GalleryMove(id, 1)),
            right: None,
        });
        self.hit_regions.push(HitRegion {
            rect: TuiRect {
                x: x + 17,
                y: y + 1,
                width: 7,
                height: 1,
            },
            left: Some(HitAction::GalleryClose(id)),
            right: None,
        });
        let Some(path) = gallery.paths.get(gallery.current) else {
            return;
        };
        overlay_text(
            frame,
            y + 2,
            x + 2,
            &clip_text(&path.display().to_string(), width - 4),
        );
        if let Some(image) = app.ctl.local_images.ready(path) {
            markdown::draw_decoded_image(
                frame,
                TuiRect {
                    x: x + 2,
                    y: y + 3,
                    width: width - 4,
                    height: height - 5,
                },
                image,
            );
        } else if let Some(error) = app.ctl.local_images.error(path) {
            overlay_text(frame, y + 4, x + 2, &clip_text(error, width - 4));
        }
    }

    /// 保存全部脏 Markdown 工作台并保留当前 Edit 模式。
    ///
    /// 适用场景：未保存确认选择 Save。示例：task+step 同时脏 -> 分别进入现有保存链。
    fn save_dirty_workbenches(&mut self, app: &WorkspaceApp) {
        let requests = self
            .markdown_workbenches
            .items
            .values()
            .filter(|item| item.editable && item.dirty())
            .map(|item| (item.target.clone(), item.editor.text.clone()))
            .collect::<Vec<_>>();
        for (target, text) in requests {
            let action = match target {
                MarkdownWorkbenchTarget::Document(path) => TuiAppAction::SaveMarkdown {
                    index: app.ctl.active_workspace(),
                    path,
                    text,
                },
                MarkdownWorkbenchTarget::Workflow(target) => TuiAppAction::SaveWorkflowMarkdown {
                    index: app.ctl.active_workspace(),
                    target,
                    text,
                },
            };
            app.queue_frontend_event(AppEvent::TuiAction(action));
        }
        for item in self.markdown_workbenches.items.values_mut() {
            if item.dirty() {
                item.saving = true;
                item.save_error = None;
            }
        }
    }

    /// 保存回显全部成功后执行被延迟的导航。
    ///
    /// 适用场景：未保存确认选择 Save。示例：保存失败 -> 保留原视图和草稿。
    fn finish_pending_markdown_navigation(&mut self, app: &mut WorkspaceApp) {
        if self.pending_markdown_navigation.is_none() {
            return;
        }
        if self
            .markdown_workbenches
            .items
            .values()
            .any(|item| item.saving)
        {
            return;
        }
        if self
            .markdown_workbenches
            .items
            .values()
            .any(MarkdownWorkbench::dirty)
        {
            self.pending_markdown_navigation = None;
            self.dirty = true;
            return;
        }
        let pending = self
            .pending_markdown_navigation
            .take()
            .expect("pending navigation checked above");
        self.apply_hit_action(pending.action, pending.x, pending.y, app);
    }

    /// 丢弃全部脏 Markdown 草稿。
    ///
    /// 适用场景：未保存确认选择 Discard。示例：恢复各自 saved_text。
    fn discard_dirty_workbenches(&mut self) {
        for item in self.markdown_workbenches.items.values_mut() {
            if item.dirty() {
                item.editor.text = item.saved_text.clone();
                item.editor.cursor = item.editor.text.len();
                item.editor.scroll = 0;
                item.saving = false;
            }
        }
    }
}

/// 等待 Markdown 保存成功后执行的点击动作。
///
/// 适用场景：Save/Discard/Cancel 切换保护。示例：Save 成功 -> SelectWorkflow。
struct PendingMarkdownNavigation {
    /// 保存成功后执行的原始动作。
    action: HitAction,
    /// 原始点击横坐标。
    x: u16,
    /// 原始点击纵坐标。
    y: u16,
}

/// 按键要发往的子终端。
#[derive(Debug, Clone, Copy)]
enum KeyTarget {
    /// 当前聚焦的 Agent pane。
    Agent,
    /// workspace terminal。
    Workspace,
    /// workspace Helix。
    Helix,
}

/// 输入时把正在查看历史的 viewport 跳回底部；已经跟随底部时什么都不做。
///
/// 不能每次输入都重建：那会让每个按键都整屏重新编码。
fn snap_terminal_to_live(
    source: &TerminalTuiOutputSource,
    scroll_offset: &mut usize,
    frame: &mut TerminalTuiFrame,
) {
    if *scroll_offset != 0 {
        *scroll_offset = 0;
        *frame = source.view(0);
    }
}

use termframe::text::display_width;

/// 构造新增 Agent 的全字段表单。
///
/// 适用场景：Add tab/row/column。示例：默认 Agent 类型来自 settings。
fn add_agent_form(
    index: usize,
    placement: AddAgentPlacement,
    kind: AgentKind,
    app: &WorkspaceApp,
) -> FormDialog {
    let tr = |key| i18n::text(app.ctl.app_language, key);
    let kinds = AgentKind::all();
    let selected = kinds.iter().position(|item| *item == kind).unwrap_or(0);
    FormDialog {
        title: tr("Add Agent").to_string(),
        fields: vec![
            FormField::Text {
                label: tr("Name").to_string(),
                value: String::new(),
            },
            FormField::Choice {
                label: tr("Agent type").to_string(),
                options: kinds.iter().map(|item| item.title().to_string()).collect(),
                selected,
            },
            FormField::Text {
                label: tr("Model").to_string(),
                value: String::new(),
            },
            new_agent_provider_field(kind, app),
            FormField::Text {
                label: tr("Effort").to_string(),
                value: String::new(),
            },
            FormField::Choice {
                label: tr("Fast mode").to_string(),
                options: vec![
                    tr("Default").to_string(),
                    tr("On").to_string(),
                    tr("Off").to_string(),
                ],
                selected: 0,
            },
            FormField::Text {
                label: tr("Work-dir").to_string(),
                value: String::new(),
            },
            FormField::Text {
                label: tr("Code work-dir").to_string(),
                value: String::new(),
            },
            FormField::Text {
                label: tr("Session ID").to_string(),
                value: String::new(),
            },
        ],
        active: 0,
        submit: FormSubmit::AddAgent { index, placement },
        error: None,
    }
}

/// Builds the provider field for the chosen agent type. Example: Claude -> `None`, `work`.
fn new_agent_provider_field(kind: AgentKind, app: &WorkspaceApp) -> FormField {
    let label = i18n::text(app.ctl.app_language, "Model provider").to_owned();
    match kind {
        AgentKind::Claude => FormField::Choice {
            label,
            options: std::iter::once(i18n::text(app.ctl.app_language, "None").to_owned())
                .chain(app.ctl.claude_provider_names.iter().cloned())
                .collect(),
            selected: 0,
        },
        AgentKind::Codex => FormField::Text {
            label,
            value: String::new(),
        },
    }
}

/// Reads the Agent type chosen in an Add Agent form. Example: Add Agent on Claude -> `Some(Claude)`.
///
/// Other forms return `None`, so callers can compare before/after a generic form input.
fn add_agent_form_kind(form: &FormDialog) -> Option<AgentKind> {
    matches!(form.submit, FormSubmit::AddAgent { .. })
        .then(|| AgentKind::all().get(form_choice(form, 1)).copied())
        .flatten()
}

/// Rebuilds the provider field after an Add Agent form switches type. Example: Codex -> Claude
/// swaps the free-text field for the profile choice list.
///
/// termframe's generic `Form` cycles choices without app context, so the swap runs here
/// afterwards; provider names belong to one Agent type and must not carry across a switch.
fn refresh_agent_provider_field(
    app: &mut WorkspaceApp,
    id: uiloop::OverlayId,
    kind_before: Option<AgentKind>,
) {
    let kind_after = match app.tui_layer_mut(id) {
        Some(TuiLayer::Form(form)) => add_agent_form_kind(form),
        _ => None,
    };
    let Some(kind) = kind_after.filter(|kind| Some(*kind) != kind_before) else {
        return;
    };
    let field = new_agent_provider_field(kind, app);
    if let Some(TuiLayer::Form(form)) = app.tui_layer_mut(id)
        && let Some(provider) = form.fields.get_mut(3)
    {
        *provider = field;
    }
}

/// 复用完整 Agent 表单创建 Workflow Agent，并填入目标默认名。
///
/// 适用场景：TUI Workflow 右键 Agent。例：Task build -> Name 默认 build。
fn workflow_agent_form(
    index: usize,
    binding: WorkflowAgentBinding,
    kind: AgentKind,
    app: &WorkspaceApp,
) -> FormDialog {
    let mut form = add_agent_form(
        index,
        AddAgentPlacement::Workflow(binding.clone()),
        kind,
        app,
    );
    form.title = format!("Workflow Agent · {}", binding.label);
    if let Some(FormField::Text { value, .. }) = form.fields.first_mut() {
        *value = binding.label;
    }
    form
}

/// Build the existing workspace relocation prompt, e.g. Change directory -> Path.
fn change_workspace_path_form(language: AppLanguage, index: usize) -> FormDialog {
    FormDialog {
        title: i18n::text(language, "Change Workspace Directory").into(),
        fields: vec![FormField::Text {
            label: i18n::text(language, "Path").into(),
            value: String::new(),
        }],
        active: 0,
        submit: FormSubmit::ChangeWorkspace(index),
        error: None,
    }
}

/// Identify the owner of a shared Agent control, e.g. a workspace slot or stable NMK actor.
#[derive(Clone)]
enum AgentMenuOwner {
    /// Ordinary workspace main or subagent slot.
    Slot(AgentTarget),
    /// NMK workspace and node id.
    Node(PathBuf, String),
}

impl WorkspaceApp {
    /// Show the editable table for its requesting workspace, e.g. a toolbar or canvas-menu click.
    pub(super) fn open_nmk_settings_table(&mut self, path: &Path) {
        if let Some(ws) = self.ctl.current_workspace().filter(|ws| ws.path == path) {
            let provider = self
                .ctl
                .workspace
                .nmk_workspace_provider(ws, AgentKind::Codex);
            self.open_tui_layer(TuiLayer::NmkSettings(Box::new(nmk_settings::Table::new(
                ws,
                &self.ctl.workspace.nmk_defaults,
                provider,
            ))));
        }
    }
}

impl AgentMenuOwner {
    /// Keep each terminal's real identity, e.g. a node receives its workspace path and never a slot index.
    fn action(
        &self,
        node: NmkAgentAction,
        classic: impl FnOnce(usize, AgentSlotId) -> TuiAppAction,
    ) -> TuiAppAction {
        match self {
            Self::Node(path, id) => TuiAppAction::ManageNmk(path.clone(), id.clone(), node),
            Self::Slot(target) => classic(target.workspace_index, target.slot.clone()),
        }
    }
}

/// Agent 的 provider 子菜单，当前选中项带 ●：Claude 是 None 加上 ~/.gsdv/claudes 里的 profile 名；
/// Codex 是 None、内置 openai 与 ~/.codex/config.toml 的 model_providers，末尾「Other...」自由输入
/// （O-50：与 GUI 的选择 + 输入一致）。
/// 示例：Claude profiles ["work"]、当前 "work" -> ["None", "● work"]；Codex 配置 ["frank"]、当前
/// "frank" -> ["None", "openai", "● frank", "Other..."]，选中后排队 SetAgentModelProvider。
fn provider_menu(app: &WorkspaceApp, owner: &AgentMenuOwner, kind: AgentKind) -> MenuItem {
    let selected = match owner {
        AgentMenuOwner::Node(path, id) => app
            .ctl
            .current_workspace()
            .filter(|ws| ws.path == *path)
            .and_then(|ws| {
                ws.nmk
                    .agent_config(id)
                    .provider_override(kind)
                    .map(str::to_owned)
            }),
        AgentMenuOwner::Slot(target) => app
            .ctl
            .agent_metadata_for_slot(target.workspace_index, &target.slot)
            .and_then(|metadata| metadata.agent_model_provider),
    };
    let openai = gsdv_core::data::CODEX_MODEL_PROVIDER_OPENAI;
    let names: Vec<&str> = match kind {
        AgentKind::Claude => app
            .ctl
            .claude_provider_names
            .iter()
            .map(String::as_str)
            .collect(),
        AgentKind::Codex => std::iter::once(openai)
            .chain(
                app.ctl
                    .codex_provider_names
                    .iter()
                    .map(String::as_str)
                    .filter(|name| *name != openai),
            )
            .collect(),
    };
    let mut providers: Vec<MenuItem> = std::iter::once("")
        .chain(names)
        .map(|provider| {
            let title = if provider.is_empty() {
                i18n::text(app.ctl.app_language, "None")
            } else {
                provider
            };
            let label = if selected.as_deref().unwrap_or_default() == provider {
                format!("● {title}")
            } else {
                title.to_owned()
            };
            menu_queue(
                &label,
                owner.action(
                    NmkAgentAction::ModelProvider(
                        (!provider.is_empty()).then(|| provider.to_owned()),
                    ),
                    |index, slot| TuiAppAction::SetAgentModelProvider {
                        index,
                        slot,
                        value: provider.to_owned(),
                    },
                ),
            )
        })
        .collect();
    // Codex takes any provider ID, so a name outside the config stays typeable.
    if kind == AgentKind::Codex {
        let mut other = agent_text_menu(
            i18n::text(app.ctl.app_language, "Set model provider..."),
            owner,
            AgentTextField::ModelProvider,
            app,
        );
        other.label = i18n::text(app.ctl.app_language, "Other...").to_owned();
        providers.push(other);
    }
    menu_submenu(
        i18n::text(app.ctl.app_language, "Set model provider"),
        quick_icons::PROVIDER,
        providers,
    )
}

/// Construct the lifecycle and launch settings common to both terminal surfaces.
/// Example: Restart -> Resume session keeps the same provider session.
fn agent_controls(
    owner: &AgentMenuOwner,
    app: &WorkspaceApp,
    kind: Option<AgentKind>,
    stopped: bool,
    effort: Option<&str>,
    fast: Option<bool>,
) -> Vec<MenuItem> {
    let tr = |key| i18n::text(app.ctl.app_language, key);
    let toggle = if stopped {
        owner.action(NmkAgentAction::Start, |index, slot| {
            TuiAppAction::StartAgent { index, slot }
        })
    } else {
        owner.action(NmkAgentAction::Stop, |index, slot| {
            TuiAppAction::StopAgent { index, slot }
        })
    };
    let mut items = vec![menu_queue(
        if stopped {
            tr("Start agent")
        } else {
            tr("Stop agent")
        },
        toggle,
    )];
    let restarts = [
        (
            tr("Resume session"),
            tr("Restart this Agent and resume its session?"),
            true,
        ),
        (
            tr("New session"),
            tr("Restart this Agent with a new session?"),
            false,
        ),
    ]
    .into_iter()
    .map(|(label, prompt, resume)| {
        let action = owner.action(NmkAgentAction::Restart { resume }, |index, slot| {
            TuiAppAction::RestartAgent {
                index,
                slot,
                resume,
            }
        });
        menu_confirm(label, prompt, action)
    })
    .collect();
    items.push(menu_submenu(
        tr("Restart agent"),
        quick_icons::RESTART,
        restarts,
    ));
    items.push(menu_separator());
    items.push(agent_text_menu(
        tr("Set model..."),
        owner,
        AgentTextField::Model,
        app,
    ));
    // Claude 的 provider 只能是 ~/.gsdv/claudes 里的 profile 名；Codex 给出已知 provider，另可自由输入。
    if let Some(kind) = kind.filter(|kind| kind.supports_model_provider()) {
        items.push(provider_menu(app, owner, kind));
    }
    if matches!(owner, AgentMenuOwner::Slot(_)) {
        items.push(agent_text_menu(
            tr("Set work-dir..."),
            owner,
            AgentTextField::WorkDir,
            app,
        ));
    }
    items.push(agent_text_menu(
        tr("Set Code work-dir..."),
        owner,
        AgentTextField::HelixWorkDir,
        app,
    ));
    if let Some(current) = kind
        && let AgentMenuOwner::Slot(target) = owner
    {
        let choices = std::iter::once(None)
            .chain(current.effort_levels().iter().copied().map(Some))
            .map(|value| {
                let name = format!(
                    "{}{}",
                    if effort == value { "● " } else { "" },
                    value.unwrap_or(tr("Default"))
                );
                let action = TuiAppAction::SetAgentEffort {
                    index: target.workspace_index,
                    slot: target.slot.clone(),
                    value: value.map(str::to_owned),
                };
                menu_queue(&name, action)
            })
            .collect();
        items.push(menu_submenu(tr("Effort"), quick_icons::EFFORT, choices));
        if current.supports_fast_mode() {
            let choices = [
                (tr("Default"), None),
                (tr("On"), Some(true)),
                (tr("Off"), Some(false)),
            ]
            .into_iter()
            .map(|(name, value)| {
                let action = TuiAppAction::SetAgentFastMode {
                    index: target.workspace_index,
                    slot: target.slot.clone(),
                    value,
                };
                menu_queue(
                    &format!("{}{name}", if fast == value { "● " } else { "" }),
                    action,
                )
            })
            .collect();
            items.push(menu_submenu(tr("Fast mode"), quick_icons::FAST, choices));
        }
    }
    let switch = AgentKind::all()
        .into_iter()
        .filter(|k| Some(*k) != kind)
        .map(|kind| {
            let action = owner.action(NmkAgentAction::Switch(kind), |index, slot| {
                TuiAppAction::SwitchAgentKind { index, slot, kind }
            });
            menu_confirm(
                kind.title(),
                if matches!(owner, AgentMenuOwner::Node(..)) {
                    tr("Switch agent and resume its previous session if available?")
                } else {
                    tr("Switching Agent type starts a new session.")
                },
                action,
            )
        })
        .collect();
    items.push(menu_submenu(
        tr("Switch agent"),
        quick_icons::SWITCH,
        switch,
    ));
    items
}

/// 构造 Agent 单文本设置菜单项。
///
/// 适用场景：model/provider/work-dir/name。示例：当前值作为表单初值。
fn agent_text_menu(
    label: &str,
    owner: &AgentMenuOwner,
    kind: AgentTextField,
    app: &WorkspaceApp,
) -> MenuItem {
    let (value, submit) = match owner {
        AgentMenuOwner::Slot(target) => {
            let meta = app
                .ctl
                .agent_metadata_for_slot(target.workspace_index, &target.slot);
            let text = meta
                .map(|m| match kind {
                    AgentTextField::Model => m.agent_model.unwrap_or_default(),
                    AgentTextField::ModelProvider => m.agent_model_provider.unwrap_or_default(),
                    AgentTextField::WorkDir => m
                        .agent_work_dir
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    AgentTextField::HelixWorkDir => m
                        .helix_work_dir
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    AgentTextField::Name => m.name,
                })
                .unwrap_or_default();
            (
                text,
                FormSubmit::AgentText {
                    target: target.clone(),
                    kind,
                },
            )
        }
        AgentMenuOwner::Node(path, id) => {
            let text = app
                .ctl
                .workspace
                .slots
                .iter()
                .map(|slot| &slot.data)
                .find(|ws| ws.path == *path)
                .and_then(|ws| {
                    let c = ws.nmk.agent_config(id);
                    match kind {
                        AgentTextField::Model => c
                            .model_override(app.ctl.workspace.nmk_agent_kind(ws, id))
                            .map(str::to_owned),
                        AgentTextField::ModelProvider => c
                            .provider_override(app.ctl.workspace.nmk_agent_kind(ws, id))
                            .map(str::to_owned),
                        AgentTextField::WorkDir => None,
                        AgentTextField::HelixWorkDir => {
                            c.helix_work_dir.as_ref().map(|p| p.display().to_string())
                        }
                        AgentTextField::Name => ws
                            .nmk
                            .managers
                            .get(id)
                            .cloned()
                            .or_else(|| ws.nmk.workers.get(id).map(|k| k.label.clone())),
                    }
                })
                .unwrap_or_default();
            (
                text,
                FormSubmit::NmkText {
                    path: path.clone(),
                    id: id.clone(),
                    kind,
                },
            )
        }
    };
    MenuItem {
        label: label.to_owned(),
        action: Some(MenuAction::Form(FormDialog {
            title: label
                .trim_end_matches("...")
                .trim_end_matches('…')
                .to_string(),
            fields: vec![FormField::Text {
                label: i18n::text(app.ctl.app_language, "Value").to_string(),
                value,
            }],
            active: 0,
            submit,
            error: None,
        })),
    }
}

/// 创建新增 Workflow Project 表单。
///
/// 适用场景：Repo 根节点右键菜单。示例：`demo` -> `gsdv-spec/ps/demo/root.md`。
fn workflow_add_project_form(
    language: AppLanguage,
    index: usize,
    spec_path: PathBuf,
) -> FormDialog {
    FormDialog {
        title: i18n::text(language, "New Workflow Project").to_string(),
        fields: vec![FormField::Text {
            label: i18n::text(language, "Project key").to_string(),
            value: String::new(),
        }],
        active: 0,
        submit: FormSubmit::WorkflowAddProject { index, spec_path },
        error: None,
    }
}

/// 创建新增 Workflow Task 表单。
///
/// 适用场景：Project 节点右键菜单。示例：`login` -> `task-login.md`。
fn workflow_add_task_form(
    language: AppLanguage,
    index: usize,
    spec_path: PathBuf,
    project_key: String,
) -> FormDialog {
    FormDialog {
        title: format!("New Task in {project_key}"),
        fields: vec![FormField::Text {
            label: i18n::text(language, "Task key").to_string(),
            value: String::new(),
        }],
        active: 0,
        submit: FormSubmit::WorkflowAddTask {
            index,
            spec_path,
            project_key,
        },
        error: None,
    }
}

/// 创建新增 Workflow Step 表单。
///
/// 适用场景：Task 节点右键菜单。示例：标题与可选单行说明 -> 新 step。
fn workflow_add_step_form(language: AppLanguage, index: usize, task_path: PathBuf) -> FormDialog {
    FormDialog {
        title: i18n::text(language, "New Workflow Step").to_string(),
        fields: vec![
            FormField::Text {
                label: i18n::text(language, "Step title").to_string(),
                value: String::new(),
            },
            FormField::Text {
                label: i18n::text(language, "Description").to_string(),
                value: String::new(),
            },
        ],
        active: 0,
        submit: FormSubmit::WorkflowAddStep { index, task_path },
        error: None,
    }
}

/// 校验并把通用表单转换成业务动作。
///
/// 适用场景：Enter。示例：空 Agent 名 -> Err。
fn submit_form(form: &FormDialog, app: &WorkspaceApp) -> std::result::Result<TuiAppAction, String> {
    match &form.submit {
        FormSubmit::AddAgent { index, placement } => {
            let name = form_text(form, 0);
            if name.trim().is_empty() {
                return Err("Agent name is required".to_string());
            }
            let kinds = AgentKind::all();
            let kind = kinds.get(form_choice(form, 1)).copied().unwrap_or_default();
            let value = TuiAgentFormValue {
                name,
                kind,
                model: form_text(form, 2),
                model_provider: match kind {
                    AgentKind::Claude => form_choice(form, 3)
                        .checked_sub(1)
                        .and_then(|index| app.ctl.claude_provider_names.get(index))
                        .cloned()
                        .unwrap_or_default(),
                    AgentKind::Codex => form_text(form, 3),
                },
                effort: form_text(form, 4),
                fast_mode: match form_choice(form, 5) {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                },
                work_dir: form_text(form, 6),
                helix_work_dir: form_text(form, 7),
                session_id: form_text(form, 8),
            };
            Ok(match placement {
                AddAgentPlacement::ExistingColumn(column_id) => TuiAppAction::AddAgent {
                    index: *index,
                    column_id: column_id.clone(),
                    value,
                },
                AddAgentPlacement::NewRow(after_row) => TuiAppAction::AddRowWithAgent {
                    index: *index,
                    after_row: *after_row,
                    value,
                },
                AddAgentPlacement::NewColumn(row_index) => TuiAppAction::AddColumnWithAgent {
                    index: *index,
                    row_index: *row_index,
                    value,
                },
                AddAgentPlacement::Workflow(binding) => TuiAppAction::AddWorkflowAgent {
                    index: *index,
                    binding: binding.clone(),
                    value,
                },
            })
        }
        FormSubmit::CreateDirectoryEntry {
            parent,
            owner,
            kind,
        } => {
            let name = directory_picker::entry_name(&form_text(form, 0), *kind)
                .map_err(|key| i18n::text(app.ctl.app_language, key).to_string())?;
            Ok(TuiAppAction::CreateDirectoryEntry {
                path: parent.join(name),
                owner: owner.clone(),
                kind: *kind,
            })
        }
        FormSubmit::ChangeWorkspace(index) => {
            let path = PathBuf::from(form_text(form, 0));
            if !path.is_dir() {
                return Err("Workspace path must be an existing directory".to_string());
            }
            Ok(TuiAppAction::ChangeWorkspaceDirectory {
                index: *index,
                path,
            })
        }
        FormSubmit::NmkText { path, id, kind } => {
            let value = form_text(form, 0);
            let value = value.trim();
            let configured = (!value.is_empty()).then(|| value.to_owned());
            let action = match kind {
                AgentTextField::Model => NmkAgentAction::Model(configured),
                AgentTextField::ModelProvider => NmkAgentAction::ModelProvider(configured),
                AgentTextField::WorkDir => return Err("NMK manages this working directory".into()),
                AgentTextField::HelixWorkDir => {
                    NmkAgentAction::HelixWorkDir(configured.map(PathBuf::from))
                }
                AgentTextField::Name => NmkAgentAction::Rename(value.to_owned()),
            };
            Ok(TuiAppAction::ManageNmk(path.clone(), id.clone(), action))
        }
        FormSubmit::NmkColumn(parent, column) => Ok(TuiAppAction::NmkSettingsEdit(
            *parent,
            nmk_settings::Edit::Column(*column, nmk_settings::Value::Text(form_text(form, 0))),
        )),
        FormSubmit::AgentText { target, kind } => {
            let value = form_text(form, 0);
            Ok(match kind {
                AgentTextField::Model => TuiAppAction::SetAgentModel {
                    index: target.workspace_index,
                    slot: target.slot.clone(),
                    value,
                },
                AgentTextField::ModelProvider => TuiAppAction::SetAgentModelProvider {
                    index: target.workspace_index,
                    slot: target.slot.clone(),
                    value,
                },
                AgentTextField::WorkDir => TuiAppAction::SetAgentWorkDir {
                    index: target.workspace_index,
                    slot: target.slot.clone(),
                    value,
                },
                AgentTextField::HelixWorkDir => TuiAppAction::SetAgentHelixWorkDir {
                    index: target.workspace_index,
                    slot: target.slot.clone(),
                    value,
                },
                AgentTextField::Name => {
                    let AgentSlotId::Subagent(id) = &target.slot else {
                        return Err("Main Agent cannot be renamed".to_string());
                    };
                    TuiAppAction::RenameSubagent {
                        index: target.workspace_index,
                        id: id.clone(),
                        name: value,
                    }
                }
            })
        }
        FormSubmit::PomodoroSettings => {
            let work_minutes = parse_form_number::<u16>(form, 0, "Work minutes")?;
            let rest_minutes = parse_form_number::<u16>(form, 1, "Rest minutes")?;
            let warning_remaining_percent = parse_form_number::<u8>(form, 2, "Warning %")?;
            if !(data::MIN_POMODORO_MINUTES..=data::MAX_POMODORO_MINUTES).contains(&work_minutes)
                || !(data::MIN_POMODORO_MINUTES..=data::MAX_POMODORO_MINUTES)
                    .contains(&rest_minutes)
            {
                return Err(format!(
                    "Minutes must be {}-{}",
                    data::MIN_POMODORO_MINUTES,
                    data::MAX_POMODORO_MINUTES
                ));
            }
            if !(data::MIN_POMODORO_WARNING_REMAINING_PERCENT
                ..=data::MAX_POMODORO_WARNING_REMAINING_PERCENT)
                .contains(&warning_remaining_percent)
            {
                return Err(format!(
                    "Warning must be {}-{}%",
                    data::MIN_POMODORO_WARNING_REMAINING_PERCENT,
                    data::MAX_POMODORO_WARNING_REMAINING_PERCENT
                ));
            }
            Ok(TuiAppAction::UpdatePomodoroSettings {
                work_minutes,
                rest_minutes,
                warning_remaining_percent,
            })
        }
        FormSubmit::NetworkSettings => Ok(TuiAppAction::UpdateNetworkSettings {
            proxy_enabled: form_choice(form, 0) == 1,
            proxy: form_text(form, 1),
            mirror_proxy_protocol: form_choice(form, 2) == 1,
            no_proxy: form_text(form, 3),
        }),
        FormSubmit::WorkflowAddProject { index, spec_path } => {
            let request = WorkflowMutationRequest::AddProject {
                spec_path: spec_path.clone(),
                project_key: form_text(form, 0),
            };
            if let Some(error) = app.ctl.workflow_mutation_key_error(&request) {
                return Err(error);
            }
            Ok(TuiAppAction::WorkflowMutation {
                index: *index,
                request,
            })
        }
        FormSubmit::WorkflowAddTask {
            index,
            spec_path,
            project_key,
        } => {
            let request = WorkflowMutationRequest::AddTask {
                spec_path: spec_path.clone(),
                project_key: project_key.clone(),
                task_key: form_text(form, 0),
            };
            if let Some(error) = app.ctl.workflow_mutation_key_error(&request) {
                return Err(error);
            }
            Ok(TuiAppAction::WorkflowMutation {
                index: *index,
                request,
            })
        }
        FormSubmit::WorkflowAddStep { index, task_path } => {
            let request = WorkflowMutationRequest::AddStep {
                task_path: task_path.clone(),
                key: form_text(form, 0),
                desc: form_text(form, 1),
            };
            if let Some(error) = app.ctl.workflow_mutation_key_error(&request) {
                return Err(error);
            }
            Ok(TuiAppAction::WorkflowMutation {
                index: *index,
                request,
            })
        }
    }
}

/// 判断增强键盘事件是否是左右 Shift 本身。
///
/// 适用场景：宿主终端用 Shift 绕过 mouse capture 进行原生选择。示例：LeftShift Press -> true。
fn is_shift_modifier_key(code: KeyCode) -> bool {
    termframe::widgets::is_shift_key(code)
}

/// 在已加载 outline 中递归展开目标目录。
///
/// 适用场景：TUI Column View 请求下一列。示例：匹配 key -> expanded=true。
fn set_outline_directory_expanded(nodes: &mut [OutlineNode], target: &Path) -> bool {
    for node in nodes {
        match node {
            OutlineNode::Root {
                key,
                expanded,
                children,
                ..
            }
            | OutlineNode::Dir {
                key,
                expanded,
                children,
                ..
            } => {
                if key == target {
                    *expanded = true;
                    return true;
                }
                if set_outline_directory_expanded(children, target) {
                    *expanded = true;
                    return true;
                }
            }
            OutlineNode::File { .. } => {}
        }
    }
    false
}

/// 解析表单中的无符号数字并返回字段级错误。
///
/// 适用场景：番茄参数。示例：`abc` -> `Work minutes must be a number`。
fn parse_form_number<T>(
    form: &FormDialog,
    index: usize,
    label: &str,
) -> std::result::Result<T, String>
where
    T: std::str::FromStr,
{
    form_text(form, index)
        .trim()
        .parse()
        .map_err(|_| format!("{label} must be a number"))
}

/// 应用级退出键 Ctrl+Q（状态栏的 `[Ctrl+Q]`），在任何终端之前由 TUI 处理。
///
/// 适用场景：键盘路由。示例：Ctrl+Q -> true；q -> false；Ctrl+C -> false。
fn is_quit_key(key: &KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q')
}

/// 表单底部的按键提示，只列这张表单真能用的键（O-50：单个文本框不提 ↑↓）。
///
/// 适用场景：绘制表单。示例：[Text] -> "Enter: Submit  Esc: Cancel"；[Text, Choice] ->
/// "Tab: Next  ↑↓: Choose"。
fn form_hint(fields: &[FormField]) -> &'static str {
    let several = fields.len() > 1;
    let choice = fields
        .iter()
        .any(|field| matches!(field, FormField::Choice { .. }));
    match (several, choice) {
        (true, true) => "Tab: Next  ↑↓: Choose",
        (true, false) => "Tab: Next",
        (false, true) => "↑↓: Choose",
        (false, false) => "Enter: Submit  Esc: Cancel",
    }
}

/// 读取文本字段，类型不匹配时返回空字符串。
///
/// 适用场景：表单提交。示例：index 越界 -> empty。
fn form_text(form: &FormDialog, index: usize) -> String {
    match form.fields.get(index) {
        Some(FormField::Text { value, .. }) => value.clone(),
        _ => String::new(),
    }
}

/// 读取 choice 字段，类型不匹配时返回 0。
///
/// 适用场景：表单提交。示例：Fast mode -> selected index。
fn form_choice(form: &FormDialog, index: usize) -> usize {
    match form.fields.get(index) {
        Some(FormField::Choice { selected, .. }) => *selected,
        _ => 0,
    }
}
