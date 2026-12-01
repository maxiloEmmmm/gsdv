use crate::gui::agent::{AgentKind, AgentLaunchConfig};
use crate::gui::data::{
    self, NetworkSettings, SubagentViewData, WorkspaceActivity, WorkspaceViewData,
};
use crate::gui::hook;
use crate::gui::repaint_gate::RepaintController;
use crate::gui::theme as gui_theme;
use alacritty_terminal::event::{Event as PtyEvent, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Row, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color as terminal_color_table;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{
    Color, CursorShape, NamedColor, Processor, Rgb, StdSyncHandler,
};
use anyhow::Result;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, FontFamily, FontId, Key, Modifiers, PointerButton,
    Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

static TERMINAL_ID: AtomicU64 = AtomicU64::new(1);
static TERMINAL_REMOTE_SESSION_ID: AtomicU64 = AtomicU64::new(1);
const TERMINAL_SCROLLBACK_HISTORY_LINES: usize = 2_000;
const TERMINAL_BELL_FLASH_DURATION: Duration = Duration::from_millis(180);
const TERMINAL_WAKEUP_FORWARD_INTERVAL: Duration = Duration::from_millis(100);
const TERMINAL_REPAINT_FORWARD_INTERVAL: Duration = Duration::from_millis(200);
const TERMINAL_TITLE_FORWARD_INTERVAL: Duration = Duration::from_millis(500);
const TERMINAL_REMOTE_EXPORT_LINES: i32 = 500;

// alacritty_terminal emits ColorRequest with its internal dynamic color indexes:
// 256 = default foreground, 257 = default background, 258 = cursor.
// The reply uses the xterm OSC dynamic color protocol: OSC 10/11/12 ; rgb:... ST.
const TERMINAL_FOREGROUND_COLOR_INDEX: usize = 256;
const TERMINAL_BACKGROUND_COLOR_INDEX: usize = 257;
const TERMINAL_CURSOR_COLOR_INDEX: usize = 258;
static UNHANDLED_PTY_EVENTS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TerminalSurfaceKind {
    Agent,
    Workspace,
    Helix,
}

/// Terminal spawn/sync 所需的 workspace 轻量元数据。
///
/// Example: workspace with large outline -> terminal receives only launch fields.
#[derive(Debug, Clone)]
pub struct TerminalWorkspaceMetadata {
    /// Workspace display name used by terminal chrome.
    pub name: String,
    /// Workspace root used for cwd, env, and history lookup.
    pub path: PathBuf,
    /// Agent implementation used when spawning an Agent terminal.
    pub agent_kind: AgentKind,
    /// Optional per-agent model override.
    pub agent_model: Option<String>,
    /// Optional per-agent model provider override.
    pub agent_model_provider: Option<String>,
    /// Optional per-agent effort override.
    pub agent_effort: Option<String>,
    /// Optional per-agent fast-mode override.
    pub agent_fast_mode: Option<bool>,
    /// Optional per-agent working directory override.
    pub agent_work_dir: Option<PathBuf>,
    /// Optional per-agent Helix lookup directory.
    pub helix_work_dir: Option<PathBuf>,
    /// Stable hook id exported to Agent child processes.
    pub agent_id: String,
    /// Last known resumable Agent session id.
    pub session_id: Option<String>,
    /// Last known Agent activity shown by terminal chrome.
    pub activity: WorkspaceActivity,
}

impl TerminalWorkspaceMetadata {
    /// Builds terminal metadata from a full workspace without cloning UI trees.
    ///
    /// Example: workspace outline with 10k nodes -> metadata has no outline field.
    pub fn from_workspace(workspace: &WorkspaceViewData) -> Self {
        Self {
            name: workspace.name.clone(),
            path: workspace.path.clone(),
            agent_kind: workspace.agent_kind,
            agent_model: workspace.agent_model.clone(),
            agent_model_provider: workspace.agent_model_provider.clone(),
            agent_effort: workspace.agent_effort.clone(),
            agent_fast_mode: workspace.agent_fast_mode,
            agent_work_dir: workspace.agent_work_dir.clone(),
            helix_work_dir: workspace.helix_work_dir.clone(),
            agent_id: workspace.agent_id.clone(),
            session_id: workspace.session_id.clone(),
            activity: workspace.activity,
        }
    }

    /// Returns metadata adjusted for one subagent slot.
    ///
    /// Example: main workspace + `lint` subagent -> title becomes `workspace · lint`.
    pub fn for_subagent(&self, subagent: &SubagentViewData) -> Self {
        let mut metadata = self.clone();
        metadata.name = format!("{} · {}", metadata.name, subagent.name);
        metadata.agent_kind = subagent.agent_kind;
        metadata.agent_model = subagent.agent_model.clone();
        metadata.agent_model_provider = subagent.agent_model_provider.clone();
        metadata.agent_effort = subagent.agent_effort.clone();
        metadata.agent_fast_mode = subagent.agent_fast_mode;
        metadata.agent_work_dir = subagent.agent_work_dir.clone();
        metadata.helix_work_dir = subagent.helix_work_dir.clone();
        metadata.agent_id = subagent.agent_id.clone();
        metadata.session_id = subagent.session_id.clone();
        metadata.activity = subagent.activity;
        metadata
    }
}

/// 返回 terminal host UI 计数标签，适用于区分当前可见 surface 类型。
fn terminal_host_ui_label(kind: TerminalSurfaceKind) -> &'static str {
    match kind {
        TerminalSurfaceKind::Agent => "terminal.host_ui.agent",
        TerminalSurfaceKind::Workspace => "terminal.host_ui.workspace",
        TerminalSurfaceKind::Helix => "terminal.host_ui.helix",
    }
}

/// 输出 Helix/terminal 输入诊断，定位快捷键是否进入 PTY。
fn terminal_input_info_events(
    kind: TerminalSurfaceKind,
    events: &[Event],
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
    shortcut_scope: TerminalInputShortcutScope,
) {
    if !terminal_input_info_enabled() {
        return;
    }
    let key_events = events
        .iter()
        .filter_map(|event| match event {
            Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
                ..
            } => Some(format!(
                "key={key:?} physical={physical_key:?} pressed={pressed} repeat={repeat} modifiers={modifiers:?}"
            )),
            Event::Text(text) => Some(format!("text={text:?}")),
            Event::Paste(text) => Some(format!("paste-len={}", text.len())),
            Event::Copy => Some("copy".to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if key_events.is_empty() {
        return;
    }
    eprintln!(
        "[gsdv][terminal-input] kind={kind:?} kitty={kitty_keyboard_protocol} scope={shortcut_scope:?} active_modifiers={modifiers:?} events={}",
        key_events.join(" | ")
    );
}

/// 输出写给 PTY 的字节诊断。
fn terminal_input_info_bytes(kind: TerminalSurfaceKind, bytes: &[u8]) {
    if !terminal_input_info_enabled() || bytes.is_empty() {
        return;
    }
    eprintln!("[gsdv][terminal-input] kind={kind:?} bytes={bytes:?}");
}

/// 判断 terminal 输入诊断是否开启。
fn terminal_input_info_enabled() -> bool {
    std::env::var_os("GSDV_TERMINAL_INPUT_INFO").is_some()
        || std::env::var_os("GSDV_HOOK_DEBUG").is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelixLaunchSpec {
    pub workdir: PathBuf,
    pub file: Option<PathBuf>,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalFileLineClick {
    /// 终端输出里的文件路径，可能是绝对路径或相对 workspace 的路径。
    pub path: PathBuf,
    /// 一基索引目标行号。
    pub line: usize,
    /// 可选结束行号，来自 `file:start-end` 形式。
    pub end_line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalOutputClick {
    /// 左键点中了尚未做文件系统分类的本地路径。
    PathCandidate(TerminalFileLineClick),
    /// 左键点中了 Agent 输出里的文件行引用。
    FileLine(TerminalFileLineClick),
    /// 左键点中了应交给文件管理器定位的本地路径。
    RevealPath(PathBuf),
    /// 左键点中了 Agent 输出里的 http/https URL。
    Url(String),
}

/// TUI 终端输出命中目标及其字符列范围。
///
/// 适用场景：点击与 hover 共用一次语法识别。示例：`a.rs:2` -> 列 4..10。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalTuiOutputMatch {
    /// URL、文件或路径点击目标。
    pub click: TerminalOutputClick,
    /// token 起始字符列，包含。
    pub start_column: usize,
    /// token 结束字符列，不包含。
    pub end_column: usize,
}

/// 本机 TUI 转发给全屏 terminal 程序的主鼠标动作。
///
/// 适用场景：Helix 接收字符坐标鼠标事件。示例：`Press` -> 光标跳到点击位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalTuiMouseKind {
    /// 主键按下。
    Press,
    /// 主键按住并移动。
    Drag,
    /// 主键松开。
    Release,
}

/// Terminal surface 一帧 UI 输出。
pub struct TerminalHostUiOutput {
    /// 实际 terminal widget 的交互响应。
    pub response: egui::Response,
    /// Agent 输入行位置，仅在调用方需要锚点时计算。
    pub input_rect: Option<Rect>,
    /// 本帧 terminal 输入字节是否提交了 Agent composer。
    pub input_submitted: bool,
    /// Agent terminal 输出里的可点击目标。
    pub output_click: Option<TerminalOutputClick>,
    /// Ctrl+点击只复制已解析目标，不执行打开动作。
    pub output_click_copy_only: bool,
}

// The shared `Surface` suffix names which terminal surface owns the input.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalInputShortcutScope {
    /// Agent 主 surface，需要保留全局 app 快捷键。
    AgentSurface,
    /// Agent 主 surface，且当前 workspace 有 Live Panel：额外让出 F3 / F4 / F6。
    AgentSurfaceWithPanel,
    /// Workspace terminal 抽屉，只保留 terminal 自己拥有的快捷键。
    WorkspaceDrawerSurface,
    /// Helix 抽屉，需要额外保留 Helix 抽屉开关。
    HelixDrawerSurface,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TerminalFileLineMatch {
    /// 匹配到的文件路径。
    path: PathBuf,
    /// 一基索引目标行号。
    line: usize,
    /// 可选结束行号，Helix 打开时当前只定位起始行。
    end_line: Option<usize>,
    /// token 起始列。
    start_column: usize,
    /// token 结束列，开区间。
    end_column: usize,
    /// 可见终端行号。
    visible_line: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TerminalUrlMatch {
    /// 匹配到的完整 URL。
    url: String,
    /// URL 在当前可见行里的起始列。
    start_column: usize,
    /// URL 在当前可见行里的结束列。
    end_column: usize,
    /// URL 所在终端可见行。
    visible_line: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProcessExit {
    pub command: String,
    pub status: String,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TerminalHostSummary {
    pub title: String,
    pub description: String,
    pub footer: String,
}

/// Terminal runtime 发给 AppEvent 的轻量通知。
///
/// 原始 PTY event 只能在 terminal runtime 内部消费；这里的事件只描述
/// UI 层需要知道的状态变化类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalRuntimeEvent {
    /// 产生事件的 terminal host id。
    pub id: u64,
    /// UI 层需要处理的粗粒度变化。
    pub kind: TerminalRuntimeEventKind,
}

/// Terminal runtime 对 UI 层暴露的粗粒度变化类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalRuntimeEventKind {
    /// 终端内容有新输出，用于刷新和 agent busy watchdog。
    Output,
    /// OSC title、退出状态等可见摘要状态发生变化。
    StateChanged,
    /// bell、光标闪烁、鼠标 cursor dirty 等只需要重绘的变化。
    Repaint,
}

/// Terminal runtime 向外投递轻量通知的函数。
pub type TerminalRuntimeEventSink = Arc<dyn Fn(TerminalRuntimeEvent) + Send + Sync + 'static>;

/// Remote WebSocket 可订阅的 terminal 只读输出源。
#[derive(Clone)]
pub struct TerminalRemoteOutputSource {
    /// alacritty terminal grid 共享状态。
    term: Arc<FairMutex<Term<TerminalEventProxy>>>,
    /// 最新 UI 主题，用于把 ANSI 颜色解析成稳定 RGB。
    theme_mode: Arc<Mutex<gui_theme::ThemeMode>>,
    /// terminal 输出变化序号接收端。
    output_rx: watch::Receiver<u64>,
}

/// 本机字符界面直接消费的 terminal 输出源。
///
/// 适用场景：`gsdv tui` 读取 emulator damage，不创建 Web 输出数据。
/// 示例：Codex 改写一行 -> `TerminalTuiUpdate::Rows`。
#[derive(Clone)]
pub struct TerminalTuiOutputSource {
    /// alacritty terminal grid 共享状态。
    term: Arc<FairMutex<Term<TerminalEventProxy>>>,
    /// 最新 UI 主题，用于生成 ANSI 样式。
    theme_mode: Arc<Mutex<gui_theme::ThemeMode>>,
    /// 本机字符界面专用输出变化序号。
    output_rx: watch::Receiver<u64>,
}

/// 本机字符界面当前可绘制的 terminal viewport。
pub type TerminalTuiFrame = termframe::term::TermFrame;

/// 本机字符界面使用的 terminal cursor 状态。
pub type TerminalTuiCursor = termframe::term::TermCursor;

/// 本机字符界面消费 terminal damage 的增量编码状态（每个 pane 一份）。
pub type TerminalTuiOutputState = termframe::term::TermView;

/// 把 gsdv 主题应用到嵌入终端 cell 颜色。
///
/// 适用场景：TUI 编码 ANSI 行。示例：Dark 主题 -> GUI 实际绘制的 RGB（含 dim、inverse）。
struct TuiTermPalette(gui_theme::ThemeMode);

impl termframe::term::Palette for TuiTermPalette {
    fn cell_colors(
        &self,
        cell: &Cell,
        colors: &alacritty_terminal::term::color::Colors,
    ) -> (termframe::Rgb, termframe::Rgb) {
        let (fg, bg) = terminal_cell_colors(cell, false, colors, self.0);
        (
            termframe::Rgb(fg.r(), fg.g(), fg.b()),
            termframe::Rgb(bg.r(), bg.g(), bg.b()),
        )
    }

    fn key(&self) -> u64 {
        match self.0 {
            gui_theme::ThemeMode::Light => 1,
            gui_theme::ThemeMode::Dark => 2,
        }
    }
}

/// Cheap Agent metadata read by the remote session-file stream.
#[derive(Debug, Clone)]
pub struct TerminalSessionMetadata {
    /// Agent provider that owns the persisted session format.
    pub agent_kind: AgentKind,
    /// Last session id received from Agent hooks.
    pub session_id: Option<String>,
}

/// Agent-change signal plus current session metadata, without terminal-grid access.
#[derive(Clone)]
pub struct TerminalSessionSource {
    /// Latest provider/session binding synchronized by the GUI owner.
    metadata: Arc<Mutex<TerminalSessionMetadata>>,
    /// PTY output changes used only to trigger one session-file stat.
    output_rx: watch::Receiver<u64>,
}

/// Remote WebSocket 对一个 Agent terminal 的独占控制句柄。
pub struct TerminalRemoteSessionControl {
    /// 本次 remote 连接的递增 id，用于忽略旧连接退出事件。
    pub session_id: u64,
    /// egui 抢占 terminal 时通知 WebSocket 退出。
    pub disconnect_rx: watch::Receiver<bool>,
}

/// Whitelisted terminal keys accepted from the remote Web composer.
#[derive(Debug, Clone, Copy)]
pub enum TerminalRemoteKey {
    /// Cursor up.
    Up,
    /// Cursor down.
    Down,
    /// Cursor left.
    Left,
    /// Cursor right.
    Right,
    /// Submit or confirm using the terminal's active keyboard protocol.
    Enter,
    /// Escape from the current terminal interaction.
    Escape,
}

/// Agent terminal 当前被 remote WebSocket 占用的状态。
struct TerminalRemoteSession {
    /// 本次 remote 连接的递增 id。
    session_id: u64,
    /// egui 抢占 terminal 时写入的断开信号。
    disconnect_tx: watch::Sender<bool>,
}

/// Remote 输出订阅端保存的行比较状态。
#[derive(Debug, Clone)]
pub struct TerminalRemoteOutputState {
    /// 上次已检查的 terminal 输出变化序号。
    output_sequence: u64,
    /// 上次已发送的 terminal 行签名。
    row_signatures: Vec<TerminalRemoteRowSignature>,
    /// 上次告知 Web 的终端滚轮转发状态。
    terminal_scroll: bool,
    /// 上次告知 Web 的 terminal 列数。
    cols: usize,
    /// 上次告知 Web 的 terminal 可见网格行数。
    screen_rows: usize,
}

/// Remote terminal 当前完整输出快照。
#[derive(Debug, Clone, Serialize)]
pub struct TerminalRemoteSnapshot {
    /// 当前 terminal 列数。
    pub cols: usize,
    /// 当前 terminal 可见网格行数，不含 scrollback。
    pub screen_rows: usize,
    /// 当前 terminal buffer 行。
    pub rows: Vec<TerminalRemoteRow>,
    /// 当前 terminal 光标。
    pub cursor: TerminalRemoteCursor,
    /// 当前主题下 remote Web 应使用的 terminal 调色板。
    pub palette: TerminalRemotePalette,
    /// 当前 TUI 是否要求 Web 将滚轮交给 PTY。
    pub terminal_scroll: bool,
}

/// Remote terminal append-only 增量输出。
#[derive(Debug, Clone, Serialize)]
pub struct TerminalRemoteAppend {
    /// 自上次发送后新增的底部行。
    pub rows: Vec<TerminalRemoteRow>,
}

/// Remote terminal 中一个原地变化的行。
#[derive(Debug, Clone, Serialize)]
pub struct TerminalRemoteRowPatch {
    /// 行在上一份 snapshot 中的数组下标。
    pub index: usize,
    /// 该下标对应的最新 terminal 行。
    pub row: TerminalRemoteRow,
}

/// Remote terminal 原屏改写的最小增量。
#[derive(Debug, Clone, Serialize)]
pub struct TerminalRemotePatch {
    /// 本帧内容发生变化的 terminal 行。
    pub rows: Vec<TerminalRemoteRowPatch>,
    /// 本帧最新 terminal 光标。
    pub cursor: TerminalRemoteCursor,
}

/// Remote terminal 输出变化分类。
#[derive(Debug, Clone, Serialize)]
pub enum TerminalRemoteUpdate {
    /// 当前 terminal buffer 与上次发送内容一致。
    Unchanged,
    /// 当前变化可以用 append-only 增量表达。
    Append(TerminalRemoteAppend),
    /// 全屏 TUI 保持网格形状，只原地改写部分行。
    Patch(TerminalRemotePatch),
    /// 当前变化需要完整 snapshot 才能表达。
    Snapshot(TerminalRemoteSnapshot),
}

/// Remote terminal 单行结构化输出。
#[derive(Debug, Clone, Serialize)]
pub struct TerminalRemoteRow {
    /// alacritty grid 逻辑行号，scrollback 为负数。
    pub line_index: i32,
    /// 本行是否由终端自动换行产生。
    pub wrapped: bool,
    /// 本行按样式合并后的文本 run。
    pub runs: Vec<TerminalRemoteRun>,
}

/// Remote terminal 一个连续同样式文本 run。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TerminalRemoteRun {
    /// run 文本，包含普通空格和零宽组合字符。
    pub text: String,
    /// 前景色，格式为 #RRGGBB。
    pub fg: String,
    /// 背景色，格式为 #RRGGBB。
    pub bg: String,
    /// 是否粗体。
    pub bold: bool,
    /// 是否斜体。
    pub italic: bool,
    /// 是否弱化。
    pub dim: bool,
    /// 是否隐藏。
    pub hidden: bool,
    /// 是否反显。
    pub inverse: bool,
    /// 下划线样式。
    pub underline: &'static str,
    /// 是否删除线。
    pub strikeout: bool,
}

/// Remote terminal 光标位置和形状。
#[derive(Debug, Clone, Serialize)]
pub struct TerminalRemoteCursor {
    /// 光标所在逻辑行号。
    pub line_index: i32,
    /// 光标所在列号。
    pub col_index: usize,
    /// 光标形状。
    pub shape: &'static str,
}

/// Remote Web 复刻 terminal 颜色时使用的主题调色板。
///
/// Example: dark mode -> background `#0b1016` and foreground `#b8c2cc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TerminalRemotePalette {
    /// 默认前景色，格式为 #RRGGBB。
    pub foreground: String,
    /// 默认背景色，格式为 #RRGGBB。
    pub background: String,
    /// 光标色，格式为 #RRGGBB。
    pub cursor: String,
    /// 弱化文字色，格式为 #RRGGBB。
    pub muted: String,
    /// 交互强调色，格式为 #RRGGBB。
    pub primary: String,
}

/// Remote append 比较使用的行签名。
#[derive(Debug, Clone, PartialEq, Eq)]
struct TerminalRemoteRowSignature {
    /// 本行是否由终端自动换行产生。
    wrapped: bool,
    /// 本行不含逻辑行号的 run 内容。
    runs: Vec<TerminalRemoteRun>,
}

/// Remote terminal 合并相邻 cell 时使用的无分配样式键。
///
/// 适用场景：构建快照时先比较样式，避免为每个 cell 创建 RGB 字符串。
/// 示例：两个默认色普通字符 -> 同一个 run。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TerminalRemoteRunStyle {
    /// 已解析的前景色。
    fg: Color32,
    /// 已解析的背景色。
    bg: Color32,
    /// 是否粗体。
    bold: bool,
    /// 是否斜体。
    italic: bool,
    /// 是否弱化。
    dim: bool,
    /// 是否隐藏。
    hidden: bool,
    /// 是否反显。
    inverse: bool,
    /// 下划线样式。
    underline: &'static str,
    /// 是否删除线。
    strikeout: bool,
}

pub trait TerminalHost {
    fn kind(&self) -> TerminalSurfaceKind;
    fn workspace_root(&self) -> &Path;
    fn summary(&self) -> TerminalHostSummary;
}

pub struct GuiTerminalHost {
    kind: TerminalSurfaceKind,
    workspace_root: PathBuf,
    /// Relative Agent output paths are checked against these roots in order.
    terminal_output_roots: Vec<PathBuf>,
    workspace_name: String,
    agent_title: String,
    session_id: Option<String>,
    activity: WorkspaceActivity,
    helix_spec: Option<HelixLaunchSpec>,
    launched_with_resume: bool,
    backend: TerminalBackend,
    /// Pending input for an NMK CLI that has not yet installed its terminal mode.
    startup_input: Vec<NodeTerminalInput>,
    /// terminal runtime 独立消费 PTY 后写入的轻量 UI 状态。
    runtime_state: Arc<Mutex<TerminalRuntimeState>>,
    /// 当前主题，供 terminal runtime 回复 OSC dynamic color query。
    runtime_theme_mode: Arc<Mutex<gui_theme::ThemeMode>>,
    /// 本机字符界面输出订阅的轻量变化信号。
    tui_output_tx: watch::Sender<u64>,
    /// Web 客户端订阅当前 Agent 时使用的轻量变化信号。
    remote_output_tx: watch::Sender<u64>,
    /// Provider/session metadata shared with the lightweight Web session stream.
    session_metadata: Arc<Mutex<TerminalSessionMetadata>>,
    /// Agent terminal 被 remote WebSocket 独占时的连接状态。
    remote_session: Option<TerminalRemoteSession>,
    /// Agent terminal 的 IME 组合态，用于 Windows 输入法按键过滤。
    ime_state: TerminalImeState,
    font: FontId,
}

/// Ordered native keystrokes and literal paste received before the interactive CLI is ready.
enum NodeTerminalInput {
    /// Bytes from the active keyboard encoder.
    Bytes(Vec<u8>),
    /// Text encoded using bracketed paste once the terminal is ready.
    Paste(String),
}

/// Agent terminal IME 状态。
#[derive(Debug, Clone, Copy, Default)]
struct TerminalImeState {
    /// 是否处于输入法组合态。
    composing: bool,
}

/// 当前 egui frame 中 IME 事件推导出的状态。
#[derive(Debug, Clone, Copy, Default)]
struct TerminalImeFrameState {
    /// 本帧按键是否应该优先交给输入法处理。
    composing_for_keys: bool,
    /// 本帧结束后保存到 terminal host 的组合态。
    composing_after: bool,
    /// 候选栏锚点需要向右临时推进的 terminal cell 数。
    anchor_extra_cells: usize,
}

/// terminal runtime 写入、UI 绘制读取的共享状态。
#[derive(Debug, Default)]
struct TerminalRuntimeState {
    /// 子进程通过 OSC title 事件请求的最近标题。
    terminal_title: Option<String>,
    /// 终端 bell 闪烁效果持续到的时间。
    bell_flash_until: Option<Instant>,
    /// 子进程退出码。
    exited_status: Option<i32>,
    /// Agent 非零退出时留给 app 弹提示的摘要。
    abnormal_exit: Option<AgentProcessExit>,
    /// 隐藏终端收到但未能落到系统剪贴板的 OSC52 文本。
    pending_clipboard_text: Option<(term::ClipboardType, String)>,
}

/// 从 egui 布局和字体指标推导出的运行时终端尺寸。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TerminalSize {
    /// 单个 cell 的 egui 物理点宽度。
    cell_width: f32,
    /// 单个 cell 的 egui 物理点高度。
    cell_height: f32,
    /// 当前字体是否允许把 ASCII 文本合并成一段绘制。
    ascii_text_runs: bool,
    /// 可见终端列数。
    cols: u16,
    /// 可见终端行数。
    lines: u16,
    /// 最近一次用于计算 grid 的 egui 布局尺寸。
    layout_size: Vec2,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            cell_width: 8.0,
            cell_height: 16.0,
            ascii_text_runs: false,
            cols: 80,
            lines: 24,
            layout_size: Vec2::ZERO,
        }
    }
}

impl From<TerminalSize> for WindowSize {
    fn from(size: TerminalSize) -> Self {
        Self {
            num_lines: size.lines,
            num_cols: size.cols,
            cell_width: size.cell_width.max(1.0).round() as u16,
            cell_height: size.cell_height.max(1.0).round() as u16,
        }
    }
}

impl TerminalRemoteOutputSource {
    /// 等待 terminal 输出变化，适用于 remote WebSocket 订阅循环。
    pub async fn changed(&mut self) -> bool {
        self.output_rx.changed().await.is_ok()
    }

    /// 导出当前完整 terminal buffer 快照和后续 append 对比状态。
    pub fn snapshot(&self) -> (TerminalRemoteSnapshot, TerminalRemoteOutputState) {
        let snapshot = terminal_remote_snapshot(self);
        let state = TerminalRemoteOutputState {
            output_sequence: *self.output_rx.borrow(),
            row_signatures: terminal_remote_row_signatures(&snapshot.rows),
            terminal_scroll: snapshot.terminal_scroll,
            cols: snapshot.cols,
            screen_rows: snapshot.screen_rows,
        };
        (snapshot, state)
    }

    /// 导出自上次状态后追加到底部的行。
    pub fn append_since(&self, state: &mut TerminalRemoteOutputState) -> TerminalRemoteAppend {
        let snapshot = terminal_remote_snapshot(self);
        let next_signatures = terminal_remote_row_signatures(&snapshot.rows);
        let start = terminal_remote_append_start(&state.row_signatures, &next_signatures);
        state.row_signatures = next_signatures;
        TerminalRemoteAppend {
            rows: start
                .filter(|start| *start < snapshot.rows.len())
                .map(|start| snapshot.rows[start..].to_vec())
                .unwrap_or_default(),
        }
    }

    /// 导出自上次状态后的最小远端更新。
    pub fn update_since(&self, state: &mut TerminalRemoteOutputState) -> TerminalRemoteUpdate {
        let output_sequence = *self.output_rx.borrow();
        if output_sequence == state.output_sequence {
            return TerminalRemoteUpdate::Unchanged;
        }
        state.output_sequence = output_sequence;

        let snapshot = terminal_remote_snapshot(self);
        let next_signatures = terminal_remote_row_signatures(&snapshot.rows);
        let mode_changed = snapshot.terminal_scroll != state.terminal_scroll;
        let grid_changed = snapshot.cols != state.cols || snapshot.screen_rows != state.screen_rows;
        if next_signatures == state.row_signatures && !mode_changed && !grid_changed {
            // 空格只移动光标，terminal 行签名不会变化；仍需通知前端刷新光标，
            // 否则空格要等到下一个可见字符改变网格后才会表现出来。
            return TerminalRemoteUpdate::Patch(TerminalRemotePatch {
                rows: Vec::new(),
                cursor: snapshot.cursor,
            });
        }

        let can_patch = snapshot.terminal_scroll
            && !mode_changed
            && !grid_changed
            && next_signatures.len() == state.row_signatures.len();
        let patch_rows = can_patch.then(|| {
            next_signatures
                .iter()
                .zip(&state.row_signatures)
                .enumerate()
                .filter(|(_, (next, previous))| next != previous)
                .map(|(index, _)| TerminalRemoteRowPatch {
                    index,
                    row: snapshot.rows[index].clone(),
                })
                .collect::<Vec<_>>()
        });

        // 全屏 TUI 滚动的是应用内部视图，不能把新画面追加成浏览器历史。
        // 网格稳定时只发变化行；模式或尺寸切换必须发完整 snapshot。
        let start = if snapshot.terminal_scroll || mode_changed {
            None
        } else {
            terminal_remote_append_start(&state.row_signatures, &next_signatures)
        };
        state.row_signatures = next_signatures;
        state.terminal_scroll = snapshot.terminal_scroll;
        state.cols = snapshot.cols;
        state.screen_rows = snapshot.screen_rows;
        if let Some(rows) = patch_rows {
            return TerminalRemoteUpdate::Patch(TerminalRemotePatch {
                rows,
                cursor: snapshot.cursor,
            });
        }
        if let Some(start) = start
            && start < snapshot.rows.len()
        {
            return TerminalRemoteUpdate::Append(TerminalRemoteAppend {
                rows: snapshot.rows[start..].to_vec(),
            });
        }

        TerminalRemoteUpdate::Snapshot(snapshot)
    }
}

impl TerminalTuiOutputSource {
    /// 读取本机字符界面首次显示的 viewport，并建立 damage 消费游标。
    ///
    /// 适用场景：pane 绑定新的 PTY。示例：scroll=0 -> 当前屏幕与状态。
    pub fn frame(&self, scroll_offset: usize) -> (TerminalTuiFrame, TerminalTuiOutputState) {
        let mut state = TerminalTuiOutputState::new(termframe::term::EncodeOptions::default());
        let mut frame = TerminalTuiFrame::default();
        let sequence = *self.output_rx.borrow();
        let palette = TuiTermPalette(terminal_tui_theme_mode(&self.theme_mode));
        let mut term = self.term.lock();
        state.update(&mut term, sequence, scroll_offset, &palette, &mut frame);
        (frame, state)
    }

    /// 子程序当前请求的键盘模式（应用光标模式、kitty 标志）。
    ///
    /// 适用场景：TUI 按目标终端的模式编码按键。示例：vim 开启 DECCKM -> Up 发 SS3 A。
    pub fn key_modes(&self) -> termframe::input::KeyModes {
        termframe::input::KeyModes::from_term_mode(*self.term.lock().mode())
    }

    /// Read the child's active mouse protocol, e.g. an SGR-enabled CLI receives cell coordinates.
    pub fn mouse_modes(&self) -> termframe::input::MouseModes {
        termframe::input::MouseModes::from_term_mode(*self.term.lock().mode())
    }

    /// 按指定滚动偏移重新读取 viewport，不触发 Web 输出路径。
    ///
    /// 适用场景：用户滚动本地 shell 历史。示例：scroll=3 -> 上移三行。
    pub fn view(&self, scroll_offset: usize) -> TerminalTuiFrame {
        let palette = TuiTermPalette(terminal_tui_theme_mode(&self.theme_mode));
        let term = self.term.lock();
        termframe::term::snapshot(
            &term,
            scroll_offset,
            &palette,
            termframe::term::EncodeOptions::default(),
        )
    }

    /// 解析 TUI viewport 指定字符位置的 URL 或文件引用。
    ///
    /// 适用场景：用户点击 Agent 输出。示例：`src/main.rs:12` -> 路径候选。
    pub fn output_match_in_row(
        &self,
        ansi_row: &str,
        column: usize,
    ) -> Option<TerminalTuiOutputMatch> {
        let line = termframe::text::ansi_plain_columns(ansi_row);
        if let Some(matched) = url_match_at_column(&line, column, 0) {
            return Some(TerminalTuiOutputMatch {
                click: TerminalOutputClick::Url(matched.url),
                start_column: matched.start_column,
                end_column: matched.end_column,
            });
        }
        let matched = terminal_output_match_at_column(&line, column, 0)?;
        Some(TerminalTuiOutputMatch {
            click: TerminalOutputClick::PathCandidate(TerminalFileLineClick {
                path: matched.path,
                line: matched.line,
                end_line: matched.end_line,
            }),
            start_column: matched.start_column,
            end_column: matched.end_column,
        })
    }

    /// 消费 emulator damage，原地更新 viewport，返回画面是否变化。
    ///
    /// 适用场景：Codex 动画、光标移动和普通输出。示例：一行 damage -> 只重编码一行。
    pub fn update(
        &self,
        state: &mut TerminalTuiOutputState,
        frame: &mut TerminalTuiFrame,
        scroll_offset: usize,
    ) -> bool {
        let sequence = *self.output_rx.borrow();
        if !state.needs_update(sequence) {
            return false;
        }
        let started = Instant::now();
        let palette = TuiTermPalette(terminal_tui_theme_mode(&self.theme_mode));
        let changed = {
            let mut term = self.term.lock();
            state.update(&mut term, sequence, scroll_offset, &palette, frame)
        };
        let (reused, encoded) = state.take_stats();
        crate::gui::perf_log::count("tui.update");
        crate::gui::perf_log::add("tui.update.rows_reused", reused);
        crate::gui::perf_log::add("tui.update.rows_encoded", encoded);
        crate::gui::perf_log::duration_us("tui.update.encode_us", started.elapsed());
        changed
    }

    /// 输出变化通知：PTY 输出序号每次变化都调用 `notify`（是否合并由调用方决定）。
    ///
    /// 适用场景：TUI 事件循环只在事件到达时醒来，需要把"有新输出"变成事件。
    /// 返回的守卫 drop 时停止通知；terminal 关闭时任务自行结束。
    pub fn watch_changes(
        &self,
        runtime: &tokio::runtime::Handle,
        notify: impl Fn() + Send + 'static,
    ) -> TerminalTuiOutputWatch {
        let mut output_rx = self.output_rx.clone();
        output_rx.mark_unchanged();
        let task = runtime.spawn(async move {
            while output_rx.changed().await.is_ok() {
                notify();
            }
        });
        TerminalTuiOutputWatch(task.abort_handle())
    }
}

/// [`TerminalTuiOutputSource::watch_changes`] 的守卫：drop 时停止通知。
pub struct TerminalTuiOutputWatch(tokio::task::AbortHandle);

impl Drop for TerminalTuiOutputWatch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl TerminalSessionSource {
    /// Waits for an Agent output or metadata change.
    ///
    /// Example: Codex writes PTY output -> session stream performs one file stat.
    pub async fn changed(&mut self) -> bool {
        self.output_rx.changed().await.is_ok()
    }

    /// Clones the small provider/session snapshot without touching the terminal grid.
    ///
    /// Example: Hook switches A to B -> returns session B on the next signal.
    pub fn metadata(&self) -> TerminalSessionMetadata {
        self.metadata
            .lock()
            .map(|metadata| metadata.clone())
            .unwrap_or_else(|error| error.into_inner().clone())
    }
}

/// 持有 PTY 事件循环，并向 egui 暴露借用渲染入口。
struct TerminalBackend {
    /// Temporary descriptor for inspecting this NMK PTY before its first raw-mode input.
    #[cfg(unix)]
    startup_tty: Option<Arc<std::fs::File>>,
    /// egui focus memory 使用的稳定 widget id。
    id: u64,
    /// PTY reader 线程更新的共享终端状态。
    term: Arc<FairMutex<Term<TerminalEventProxy>>>,
    /// 写入 alacritty event loop 的字节和 resize 消息发送端。
    notifier: Notifier,
    /// 最近一次发送给 PTY 和 emulator 的终端尺寸。
    size: TerminalSize,
    /// terminal runtime 回复 TextAreaSizeRequest 使用的最新尺寸。
    runtime_size: Arc<Mutex<TerminalSize>>,
    /// PTY 内容变化是否允许唤醒 egui repaint。
    repaint_enabled: Arc<AtomicBool>,
    /// 终端本地动画和 PTY 事件共用的 FPS 控制器。
    repaint_controller: RepaintController,
}

/// 将 alacritty 终端事件轻量转发到 UI 线程。
#[derive(Clone)]
struct TerminalEventProxy {
    /// 终端唯一 id，用于多终端路由。
    id: u64,
    /// 终端内部事件通道，只能由 terminal runtime 独立消费。
    tx: UnboundedSender<(u64, PtyEvent)>,
    /// egui context 只用于唤醒 immediate-mode render loop。
    egui_ctx: egui::Context,
    /// 终端输出唤醒 repaint 时使用的全局 FPS 控制器。
    repaint_controller: RepaintController,
    /// 当前终端是否允许 PTY 输出唤醒 repaint。
    ///
    /// repaint 只是唤醒 app update；状态变化由 terminal runtime 投 AppEvent。
    repaint_enabled: Arc<AtomicBool>,
    /// 独立于桌面 UI 节流的 Web terminal 输出变化信号。
    remote_output_tx: watch::Sender<u64>,
    /// 本机字符界面直接消费的 terminal 输出变化信号。
    tui_output_tx: watch::Sender<u64>,
    /// 高频 PTY 通知节流的毫秒起点。
    throttle_origin: Instant,
    /// 下一次允许转发 Wakeup 的毫秒刻度。
    next_wakeup_forward_ms: Arc<AtomicU64>,
    /// 下一次允许转发 repaint-only 事件的毫秒刻度。
    next_repaint_forward_ms: Arc<AtomicU64>,
    /// 下一次允许转发 title 状态事件的毫秒刻度。
    next_title_forward_ms: Arc<AtomicU64>,
    /// NMK consumes native OSC titles as turn state.
    preserve_titles: bool,
}

impl EventListener for TerminalEventProxy {
    fn send_event(&self, event: PtyEvent) {
        if matches!(event, PtyEvent::Wakeup) {
            crate::gui::perf_log::count("terminal.proxy.wakeup");
            if self.tui_output_tx.receiver_count() > 0 {
                self.tui_output_tx
                    .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
            }
            if self.remote_output_tx.receiver_count() > 0 {
                // Web terminal 自己在 WebSocket 层合帧；没有具体 Agent 订阅时
                // receiver_count 为零，不能为未使用的 Web 功能制造任何工作。
                self.remote_output_tx
                    .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
            }
            if !self.forward_due(
                &self.next_wakeup_forward_ms,
                TERMINAL_WAKEUP_FORWARD_INTERVAL,
            ) {
                crate::gui::perf_log::count("terminal.proxy.wakeup_coalesced");
                return;
            }
            // 触发条件：PTY 读线程解析到新的终端内容。
            // 不能只 repaint：watchdog 需要看到输出事件本身。
            // 防止后台 Agent 正常输出时被误判为卡死。
            let _ = self.tx.send((self.id, event));
            if self.repaint_enabled.load(Ordering::Relaxed) {
                self.repaint_controller.request_repaint(&self.egui_ctx);
            }
            return;
        }
        if matches!(
            event,
            PtyEvent::MouseCursorDirty | PtyEvent::CursorBlinkingChange
        ) {
            crate::gui::perf_log::count("terminal.proxy.repaint_only");
            if !self.forward_due(
                &self.next_repaint_forward_ms,
                TERMINAL_REPAINT_FORWARD_INTERVAL,
            ) {
                crate::gui::perf_log::count("terminal.proxy.repaint_only_coalesced");
                return;
            }
            let _ = self.tx.send((self.id, event));
            if self.repaint_enabled.load(Ordering::Relaxed) {
                self.repaint_controller.request_repaint(&self.egui_ctx);
            }
            return;
        }
        if matches!(event, PtyEvent::Title(_) | PtyEvent::ResetTitle) {
            crate::gui::perf_log::count("terminal.proxy.title");
            // A fast turn may complete within one title interval. Dropping its final
            // Ready would leave a background NMK node permanently busy.
            if !self.preserve_titles
                && !self.forward_due(&self.next_title_forward_ms, TERMINAL_TITLE_FORWARD_INTERVAL)
            {
                crate::gui::perf_log::count("terminal.proxy.title_coalesced");
                return;
            }
            let _ = self.tx.send((self.id, event));
            if self.repaint_enabled.load(Ordering::Relaxed) {
                self.repaint_controller.request_repaint(&self.egui_ctx);
            }
            return;
        }
        crate::gui::perf_log::count("terminal.proxy.other");
        let _ = self.tx.send((self.id, event));
        if self.repaint_enabled.load(Ordering::Relaxed) {
            self.repaint_controller.request_repaint(&self.egui_ctx);
        }
    }
}

impl TerminalEventProxy {
    /// 判断高频 PTY 通知是否到达转发时间片。
    fn forward_due(&self, next_forward_ms: &AtomicU64, interval: Duration) -> bool {
        let now_ms = terminal_elapsed_millis(self.throttle_origin);
        let current = next_forward_ms.load(Ordering::Acquire);
        if current > now_ms {
            return false;
        }
        next_forward_ms.store(
            now_ms.saturating_add(terminal_duration_millis(interval)),
            Ordering::Release,
        );
        true
    }
}

/// 计算 terminal 节流起点到现在经过的毫秒数。
fn terminal_elapsed_millis(origin: Instant) -> u64 {
    origin.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

/// 将 terminal 节流间隔转成至少 1ms 的毫秒数。
fn terminal_duration_millis(duration: Duration) -> u64 {
    (duration.as_millis().min(u128::from(u64::MAX)) as u64).max(1)
}

impl TerminalBackend {
    /// 创建 PTY-backed terminal 并启动 alacritty reader 线程。
    fn new(
        id: u64,
        egui_ctx: egui::Context,
        event_tx: UnboundedSender<(u64, PtyEvent)>,
        settings: BackendSettings,
        env: HashMap<String, String>,
    ) -> Result<Self> {
        let pty_config = tty::Options {
            shell: Some(tty::Shell::new(settings.shell, settings.args)),
            working_directory: settings.working_directory,
            env,
            ..tty::Options::default()
        };
        let size = TerminalSize::default();
        let runtime_size = Arc::new(Mutex::new(size));
        let pty = tty::new(&pty_config, size.into(), id)?;
        #[cfg(unix)]
        let startup_tty = settings
            .check_input_mode
            .then(|| pty.file().try_clone().map(Arc::new))
            .transpose()?;
        let repaint_enabled = Arc::new(AtomicBool::new(false));
        let throttle_origin = Instant::now();
        let proxy = TerminalEventProxy {
            id,
            tx: event_tx,
            egui_ctx,
            repaint_controller: settings.repaint_controller,
            repaint_enabled: repaint_enabled.clone(),
            remote_output_tx: settings.remote_output_tx,
            tui_output_tx: settings.tui_output_tx,
            throttle_origin,
            next_wakeup_forward_ms: Arc::new(AtomicU64::new(0)),
            next_repaint_forward_ms: Arc::new(AtomicU64::new(0)),
            next_title_forward_ms: Arc::new(AtomicU64::new(0)),
            preserve_titles: settings.check_input_mode,
        };
        let repaint_controller = proxy.repaint_controller.clone();
        let term = Term::new(
            terminal_config(),
            &AlacrittyTermSize::from(size),
            proxy.clone(),
        );
        let term = Arc::new(FairMutex::new(term));
        if let Some(history) = settings.initial_history.as_deref() {
            restore_terminal_history(&term, history);
        }
        let event_loop = EventLoop::new(term.clone(), proxy, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        let _pty_thread = event_loop.spawn();

        Ok(Self {
            #[cfg(unix)]
            startup_tty,
            id,
            term,
            notifier,
            size,
            runtime_size,
            repaint_enabled,
            repaint_controller,
        })
    }

    /// 仅在终端 surface 可见时启用 repaint 唤醒。
    fn set_repaint_enabled(&self, enabled: bool) {
        self.repaint_enabled.store(enabled, Ordering::Relaxed);
    }

    /// 通过 alacritty notifier 向子进程写入字节。
    fn write_bytes(&self, bytes: Vec<u8>) {
        // 触发条件：用户输入时 terminal viewport 仍在 scrollback。
        // 不能只 notify PTY：旧 BackendCommand::Write 会先滚到底部。
        // 防止回归：输入进了 Codex，但可见区域还停在历史输出。
        self.term.lock().scroll_display(Scroll::Bottom);
        self.notifier.notify(bytes);
    }

    /// 向子进程写入一批不可拆分的远程输入，并保留 channel 错误。
    ///
    /// Example: `hello + Enter` -> one PTY input message or an error.
    fn try_write_bytes(&self, bytes: Vec<u8>) -> Result<(), String> {
        // 远程 API 必须能区分“已经交给 PTY”和“PTY 已退出”；Notifier
        // 会吞掉 send 错误，导致浏览器收到假 200，因此这里直接使用 sender。
        self.term.lock().scroll_display(Scroll::Bottom);
        self.notifier
            .0
            .send(Msg::Input(bytes.into()))
            .map_err(|_| "agent terminal input channel is closed".to_string())
    }

    /// host drop 时通知 PTY reader 退出。
    fn shutdown(&self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }

    /// 同步 resize terminal emulator grid 和底层 PTY。
    fn resize(&mut self, layout_size: Vec2, font_measure: TerminalFontMeasure) {
        let cell_width = font_measure.cell_size.x.max(1.0);
        let cell_height = font_measure.cell_size.y.max(1.0);
        let cols = (layout_size.x / cell_width).floor().max(1.0) as u16;
        let lines = (layout_size.y / cell_height).floor().max(1.0) as u16;
        let next = TerminalSize {
            cell_width,
            cell_height,
            ascii_text_runs: font_measure.ascii_text_runs,
            cols,
            lines,
            layout_size,
        };
        self.apply_resize(next);
    }

    /// 按 terminal grid 尺寸同步 emulator 和底层 PTY。
    fn resize_cells(&mut self, cols: u16, lines: u16) {
        let next = TerminalSize {
            cols,
            lines,
            layout_size: Vec2::new(
                self.size.cell_width * f32::from(cols),
                self.size.cell_height * f32::from(lines),
            ),
            ..self.size
        };
        self.apply_resize(next);
    }

    /// 应用已经计算好的 terminal 尺寸。
    fn apply_resize(&mut self, next: TerminalSize) {
        if next == self.size {
            return;
        }

        self.size = next;
        if let Ok(mut runtime_size) = self.runtime_size.lock() {
            *runtime_size = next;
        }
        self.notifier.on_resize(next.into());
        self.term.lock().resize(AlacrittyTermSize::new(
            next.cols as usize,
            next.lines as usize,
        ));
    }

    /// Converts egui drag coordinates into an alacritty grid point.
    fn selection_point(&self, rect: Rect, pos: Pos2) -> Point {
        let x = (pos.x - rect.left()).max(0.0);
        let y = (pos.y - rect.top()).max(0.0);
        let col = ((x / self.size.cell_width).floor() as usize)
            .min(self.size.cols.saturating_sub(1) as usize);
        let line = ((y / self.size.cell_height).floor() as usize)
            .min(self.size.lines.saturating_sub(1) as usize);
        let display_offset = self.term.lock().grid().display_offset();
        Point::new(Line(line as i32 - display_offset as i32), Column(col))
    }

    /// Starts a simple selection used by copy normalization.
    fn start_selection(&mut self, rect: Rect, pos: Pos2) {
        self.start_selection_with_type(rect, pos, SelectionType::Simple);
    }

    /// Starts a terminal selection with the requested alacritty expansion mode.
    fn start_selection_with_type(&mut self, rect: Rect, pos: Pos2, ty: SelectionType) {
        let point = self.selection_point(rect, pos);
        self.term.lock().selection = Some(Selection::new(ty, point, Side::Left));
    }

    /// Updates the active selection while the pointer is dragged.
    fn update_selection(&mut self, rect: Rect, pos: Pos2) {
        let point = self.selection_point(rect, pos);
        let mut term = self.term.lock();
        if let Some(selection) = &mut term.selection {
            selection.update(point, Side::Right);
        }
    }

    /// Scrolls the terminal display or sends alternate-screen cursor keys.
    fn scroll(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        let mut term = self.term.lock();
        if term
            .mode()
            .contains(TermMode::ALTERNATE_SCROLL | TermMode::ALT_SCREEN)
        {
            let line_cmd = if delta > 0 { b'A' } else { b'B' };
            let mut content = Vec::new();
            for _ in 0..delta.abs() {
                content.push(0x1b);
                content.push(b'O');
                content.push(line_cmd);
            }
            drop(term);
            self.write_bytes(content);
        } else {
            term.grid_mut().scroll_display(Scroll::Delta(delta));
        }
    }

    /// Scrolls a remote Web terminal using the active terminal input mode.
    /// Example: mouse mode, delta=2, cell=(46,13) -> two wheel-up reports there.
    fn scroll_remote(&mut self, delta: i32, pointer_cell: Option<(u16, u16)>) {
        if delta == 0 {
            return;
        }
        let mode = *self.term.lock().mode();
        if !mode.intersects(TermMode::MOUSE_MODE) {
            self.scroll(delta);
            return;
        }

        let event_code = if delta > 0 { 64 } else { 65 };
        // Mouse-aware TUIs can scope scrolling to the pane below the pointer.
        // Old Web clients omit coordinates, so keep the historical center fallback.
        let (col, line) = pointer_cell
            .map(|(col, line)| {
                (
                    usize::from(col).clamp(1, usize::from(self.size.cols).max(1)),
                    usize::from(line).clamp(1, usize::from(self.size.lines).max(1)),
                )
            })
            .unwrap_or_else(|| {
                (
                    usize::from(self.size.cols).div_ceil(2).max(1),
                    usize::from(self.size.lines).div_ceil(2).max(1),
                )
            });
        let mut bytes = Vec::new();
        for _ in 0..delta.unsigned_abs() {
            terminal_mouse_report_at_cell(&mut bytes, event_code, col, line, mode);
        }
        self.write_bytes(bytes);
    }

    /// 把本机 TUI 的主鼠标动作编码给接管鼠标的全屏程序。
    ///
    /// 适用场景：Helix 鼠标定位与拖选。示例：第 5 列按下 -> SGR mouse press。
    fn send_tui_primary_mouse(&mut self, kind: TerminalTuiMouseKind, column: u16, row: u16) {
        let mode = *self.term.lock().mode();
        if !mode.intersects(TermMode::MOUSE_MODE) {
            return;
        }
        let event_code = match kind {
            TerminalTuiMouseKind::Press => 0,
            TerminalTuiMouseKind::Drag
                if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) =>
            {
                32
            }
            TerminalTuiMouseKind::Drag => return,
            TerminalTuiMouseKind::Release => 3,
        };
        // 触发条件：crossterm 给出零基字符坐标，终端鼠标协议要求一基坐标。
        // 不能直接复用 egui 像素换算：本机 TUI 没有像素 rect。
        // 防止回归：点击首行首列被错误夹到其他位置，或越过 PTY grid。
        let col = usize::from(column)
            .saturating_add(1)
            .min(usize::from(self.size.cols).max(1));
        let line = usize::from(row)
            .saturating_add(1)
            .min(usize::from(self.size.lines).max(1));
        let mut bytes = Vec::new();
        terminal_mouse_report_at_cell(&mut bytes, event_code, col, line, mode);
        self.write_bytes(bytes);
    }
}

impl Drop for TerminalBackend {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Drop for GuiTerminalHost {
    fn drop(&mut self) {
        if self.kind != TerminalSurfaceKind::Workspace {
            return;
        }
        let history = terminal_history_snapshot(&self.backend);
        if history.trim().is_empty() {
            return;
        }
        let _ = data::save_workspace_terminal_history(&self.workspace_root, &history);
    }
}

/// Backend settings needed to spawn a terminal child process.
struct BackendSettings {
    /// Watch termios until a new NMK terminal takes control of its input.
    check_input_mode: bool,
    /// Program to execute inside the PTY.
    shell: String,
    /// Arguments passed to the program.
    args: Vec<String>,
    /// Optional working directory for the child process.
    working_directory: Option<PathBuf>,
    /// 终端驱动 repaint 时使用的全局 FPS 控制器。
    repaint_controller: RepaintController,
    /// Web terminal 订阅的 PTY 输出变化信号。
    remote_output_tx: watch::Sender<u64>,
    /// 本机字符界面订阅的 PTY 输出变化信号。
    tui_output_tx: watch::Sender<u64>,
    /// 子进程输出前先写入模拟器的历史文本快照。
    initial_history: Option<String>,
}

/// Minimal terminal dimensions implementation accepted by alacritty.
struct AlacrittyTermSize {
    /// Number of terminal columns.
    cols: usize,
    /// Number of terminal rows.
    lines: usize,
}

impl AlacrittyTermSize {
    /// Creates emulator dimensions from visible columns and rows.
    fn new(cols: usize, lines: usize) -> Self {
        Self { cols, lines }
    }
}

impl From<TerminalSize> for AlacrittyTermSize {
    fn from(size: TerminalSize) -> Self {
        Self::new(size.cols as usize, size.lines as usize)
    }
}

impl Dimensions for AlacrittyTermSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

impl GuiTerminalHost {
    pub fn spawn(
        egui_ctx: &egui::Context,
        workspace: &TerminalWorkspaceMetadata,
        kind: TerminalSurfaceKind,
        agent_launch: &AgentLaunchConfig,
        network_settings: &NetworkSettings,
        repaint_controller: RepaintController,
        theme_mode: gui_theme::ThemeMode,
        runtime_handle: Handle,
        event_sink: TerminalRuntimeEventSink,
    ) -> Result<Self> {
        Self::spawn_with_agent_session(
            egui_ctx,
            workspace,
            kind,
            agent_launch,
            network_settings,
            repaint_controller,
            theme_mode,
            runtime_handle,
            event_sink,
            workspace.session_id.as_deref(),
            None,
        )
    }

    pub fn spawn_without_resume(
        egui_ctx: &egui::Context,
        workspace: &TerminalWorkspaceMetadata,
        agent_launch: &AgentLaunchConfig,
        network_settings: &NetworkSettings,
        repaint_controller: RepaintController,
        theme_mode: gui_theme::ThemeMode,
        runtime_handle: Handle,
        event_sink: TerminalRuntimeEventSink,
    ) -> Result<Self> {
        Self::spawn_with_agent_session(
            egui_ctx,
            workspace,
            TerminalSurfaceKind::Agent,
            agent_launch,
            network_settings,
            repaint_controller,
            theme_mode,
            runtime_handle,
            event_sink,
            None,
            None,
        )
    }

    /// Launch a terminal with optional NMK role and process credentials. Example: resumed K keeps its own thread.
    pub(super) fn spawn_with_agent_session(
        egui_ctx: &egui::Context,
        workspace: &TerminalWorkspaceMetadata,
        kind: TerminalSurfaceKind,
        agent_launch: &AgentLaunchConfig,
        network_settings: &NetworkSettings,
        repaint_controller: RepaintController,
        theme_mode: gui_theme::ThemeMode,
        runtime_handle: Handle,
        event_sink: TerminalRuntimeEventSink,
        agent_session_id: Option<&str>,
        node: Option<(&str, HashMap<String, String>)>,
    ) -> Result<Self> {
        let id = TERMINAL_ID.fetch_add(1, Ordering::Relaxed);
        let (event_tx, pty_events) = unbounded_channel();
        let runtime_state = Arc::new(Mutex::new(TerminalRuntimeState::default()));
        let runtime_theme_mode = Arc::new(Mutex::new(theme_mode));
        let (remote_output_tx, _) = watch::channel(0_u64);
        let (tui_output_tx, _) = watch::channel(0_u64);
        let session_metadata = Arc::new(Mutex::new(TerminalSessionMetadata {
            agent_kind: workspace.agent_kind,
            session_id: workspace.session_id.clone(),
        }));
        let shell = terminal_command(workspace, kind);
        let mut args = terminal_args(workspace, kind, id, agent_launch, agent_session_id)?;
        let mut env = terminal_env(workspace, kind, network_settings);
        let check_input_mode = node.is_some();
        if let Some((role_prompt, node_env)) = node {
            env.extend(node_env);
            // Only the instance-owned registration hook binds this node. A globally installed
            // hook might belong to an older gsdv release, including during isolated runs.
            env.insert("GSDV_NMK_MANAGED_HOOK".into(), "1".into());
            match workspace.agent_kind {
                AgentKind::Codex => {
                    // The daemon belongs to the user's other Codex sessions. An embedded
                    // server inherits this node's socket, capability, and working directory.
                    args.splice(0..0, ["--no-daemon".to_owned()]);
                    if agent_session_id.is_none() {
                        args.splice(
                            0..0,
                            [
                                "-C".into(),
                                terminal_working_directory(workspace, kind)
                                    .display()
                                    .to_string(),
                            ],
                        );
                    }
                    args.extend([
                        "-c".to_owned(),
                        format!(
                            "developer_instructions={}",
                            serde_json::to_string(role_prompt)?
                        ),
                        "-c".to_owned(),
                        r#"tui.terminal_title=["run-state"]"#.to_owned(),
                        // NMK Codex nodes take turn state from the title and the session from
                        // `nmk connect`, so the global gsdv hooks only no-op here. Each one is
                        // still a `$SHELL -c` + gsdv exec around every model request, which
                        // under load timed out at 5 s; this session runs none of them.
                        "-c".to_owned(),
                        "features.hooks=false".to_owned(),
                    ]);
                    // SessionStart is delayed until the first model turn in Codex. Its native
                    // local shell receives CODEX_THREAD_ID at startup, even on an idle thread.
                    args.extend(["--".into(), r#"! "$GSDV_BIN" nmk connect"#.into()]);
                }
                AgentKind::Claude => {
                    let exe = std::env::current_exe()?;
                    let hook = format!(
                        "{} agent-status-hook --nmk",
                        crate::shell_quote(&crate::agent_hook_shell_path(&exe))
                    );

                    let hook = serde_json::json!([{"hooks":[{"type":"command","command":hook}]}]);
                    let settings = serde_json::json!({
                        "hooks": {
                            "SessionStart": hook,
                            "UserPromptSubmit": hook,
                            "PreToolUse": hook,
                            "Stop": hook,
                            "SessionEnd": hook,
                        }
                    });
                    // 选了 Claude provider 时 args 里已有一个 `--settings <profile 路径>`。
                    // 为什么合并：同时传两个 --settings 时 Claude 的取舍不确定，可能让 nmk hook 或
                    // provider 之一失效；按"nmk 优先"合并成一份写进用户私有文件，凭据不进命令行。
                    let settings = match args.iter().position(|arg| arg == "--settings") {
                        Some(at) if at + 1 < args.len() => {
                            let profile = args.drain(at..at + 2).nth(1).unwrap_or_default();
                            super::claude_provider::merged_settings_file(
                                &profile,
                                &settings,
                                &format!("nmk-{id}"),
                            )?
                        }
                        _ => settings.to_string(),
                    };
                    args.extend([
                        "--settings".into(),
                        settings,
                        "--append-system-prompt".to_owned(),
                        role_prompt.to_owned(),
                    ])
                }
            }
        }

        let working_directory = terminal_working_directory(workspace, kind);
        let launch_command = command_display(&shell, &args);
        let initial_history = (kind == TerminalSurfaceKind::Workspace)
            .then(|| data::load_workspace_terminal_history(&workspace.path));
        let launched_with_resume = kind == TerminalSurfaceKind::Agent
            && args.iter().any(|arg| arg == "resume" || arg == "--resume");
        let launched_session_id = launched_with_resume
            .then(|| agent_session_id.map(str::to_string))
            .flatten();
        let backend = spawn_backend_with_env(
            id,
            egui_ctx.clone(),
            event_tx,
            BackendSettings {
                check_input_mode,
                shell,
                args,
                working_directory: Some(working_directory),
                repaint_controller,
                remote_output_tx: remote_output_tx.clone(),
                tui_output_tx: tui_output_tx.clone(),
                initial_history,
            },
            env,
        )?;
        // A child may flush canonical input when it first enters raw mode, even after PTY creation.
        // Probe only at startup and use a weak file reference so closing a node cancels the probe.
        #[cfg(unix)]
        if let Some(tty) = &backend.startup_tty {
            let tty = Arc::downgrade(tty);
            let state = Arc::downgrade(&runtime_state);
            let ready = event_sink.clone();
            runtime_handle.spawn(async move {
                while let Some(file) = tty.upgrade() {
                    if node_tty_ready(&file) {
                        ready(TerminalRuntimeEvent {
                            id,
                            kind: TerminalRuntimeEventKind::StateChanged,
                        });
                        return;
                    }
                    if state
                        .upgrade()
                        .is_none_or(|state| state.lock().is_ok_and(|s| s.exited_status.is_some()))
                    {
                        return;
                    }
                    drop(file);
                    tokio::time::sleep(Duration::from_millis(12)).await;
                }
            });
        }
        spawn_terminal_runtime_drainer(
            runtime_handle,
            TerminalRuntimeDrainer {
                id,
                kind,
                command: launch_command.clone(),
                launched_session_id: launched_session_id.clone(),
                events: pty_events,
                term: Arc::downgrade(&backend.term),
                notifier: backend.notifier.0.clone(),
                runtime_size: backend.runtime_size.clone(),
                runtime_state: runtime_state.clone(),
                runtime_theme_mode: runtime_theme_mode.clone(),
                event_sink,
            },
        );

        Ok(Self {
            kind,
            workspace_root: workspace.path.clone(),
            terminal_output_roots: terminal_output_search_roots(workspace),
            workspace_name: workspace.name.clone(),
            agent_title: workspace.agent_kind.title().to_string(),
            session_id: workspace.session_id.clone(),
            activity: workspace.activity,
            helix_spec: None,
            launched_with_resume,
            backend,
            runtime_state,
            runtime_theme_mode,
            tui_output_tx,
            remote_output_tx,
            session_metadata,
            remote_session: None,
            startup_input: Vec::new(),
            ime_state: TerminalImeState::default(),
            font: FontId::monospace(14.0),
        })
    }

    pub fn spawn_helix(
        egui_ctx: &egui::Context,
        workspace: &TerminalWorkspaceMetadata,
        spec: HelixLaunchSpec,
        network_settings: &NetworkSettings,
        repaint_controller: RepaintController,
        theme_mode: gui_theme::ThemeMode,
        runtime_handle: Handle,
        event_sink: TerminalRuntimeEventSink,
    ) -> Result<Self> {
        let id = TERMINAL_ID.fetch_add(1, Ordering::Relaxed);
        let (event_tx, pty_events) = unbounded_channel();
        let runtime_state = Arc::new(Mutex::new(TerminalRuntimeState::default()));
        let runtime_theme_mode = Arc::new(Mutex::new(theme_mode));
        let (remote_output_tx, _) = watch::channel(0_u64);
        let (tui_output_tx, _) = watch::channel(0_u64);
        let session_metadata = Arc::new(Mutex::new(TerminalSessionMetadata {
            agent_kind: workspace.agent_kind,
            session_id: None,
        }));
        let args = helix_args(&spec);
        let launch_command = command_display("hx", &args);
        let backend = spawn_backend_with_env(
            id,
            egui_ctx.clone(),
            event_tx,
            BackendSettings {
                check_input_mode: false,
                shell: "hx".to_string(),
                args,
                working_directory: Some(spec.workdir.clone()),
                repaint_controller,
                remote_output_tx: remote_output_tx.clone(),
                tui_output_tx: tui_output_tx.clone(),
                initial_history: None,
            },
            terminal_env(workspace, TerminalSurfaceKind::Helix, network_settings),
        )?;
        spawn_terminal_runtime_drainer(
            runtime_handle,
            TerminalRuntimeDrainer {
                id,
                kind: TerminalSurfaceKind::Helix,
                command: launch_command.clone(),
                launched_session_id: None,
                events: pty_events,
                term: Arc::downgrade(&backend.term),
                notifier: backend.notifier.0.clone(),
                runtime_size: backend.runtime_size.clone(),
                runtime_state: runtime_state.clone(),
                runtime_theme_mode: runtime_theme_mode.clone(),
                event_sink,
            },
        );

        Ok(Self {
            kind: TerminalSurfaceKind::Helix,
            workspace_root: spec.workdir.clone(),
            terminal_output_roots: vec![spec.workdir.clone()],
            workspace_name: workspace.name.clone(),
            agent_title: String::new(),
            session_id: None,
            activity: WorkspaceActivity::Unknown,
            helix_spec: Some(spec),
            launched_with_resume: false,
            backend,
            runtime_state,
            runtime_theme_mode,
            tui_output_tx,
            remote_output_tx,
            session_metadata,
            remote_session: None,
            startup_input: Vec::new(),
            ime_state: TerminalImeState::default(),
            font: FontId::monospace(14.0),
        })
    }

    /// Updates cheap workspace metadata shown around an existing terminal.
    pub fn sync_workspace_metadata(&mut self, workspace: &TerminalWorkspaceMetadata) {
        // Trigger: the UI calls this while an already-spawned terminal is drawn.
        // Why not always clone: draw paths run frequently and status rarely changes.
        // Prevents: per-frame String clones from dominating allocation profiles.
        if self.workspace_name != workspace.name {
            self.workspace_name = workspace.name.clone();
        }
        if self.session_id != workspace.session_id {
            self.session_id = workspace.session_id.clone();
        }
        self.activity = workspace.activity;
        let metadata_changed = self
            .session_metadata
            .lock()
            .map(|metadata| {
                metadata.agent_kind != workspace.agent_kind
                    || metadata.session_id != workspace.session_id
            })
            .unwrap_or(true);
        if metadata_changed {
            let mut metadata = self
                .session_metadata
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            metadata.agent_kind = workspace.agent_kind;
            metadata.session_id = workspace.session_id.clone();
            drop(metadata);
            // Session rollover may arrive from a Hook before the PTY emits more bytes.
            if self.remote_output_tx.receiver_count() > 0 {
                self.remote_output_tx
                    .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
            }
        }
        if self.kind == TerminalSurfaceKind::Agent {
            self.terminal_output_roots = terminal_output_search_roots(workspace);
        }
        if self.kind == TerminalSurfaceKind::Agent {
            let title = workspace.agent_kind.title();
            if self.agent_title != title {
                self.agent_title = title.to_string();
            }
        }
    }

    pub fn helix_spec(&self) -> Option<&HelixLaunchSpec> {
        self.helix_spec.as_ref()
    }

    /// 返回 terminal host 稳定 id，用于 AppEvent 轻量通知路由。
    pub fn id(&self) -> u64 {
        self.backend.id
    }

    /// 返回 remote agent 输出订阅使用的只读输出源。
    pub fn remote_output_source(&self) -> TerminalRemoteOutputSource {
        TerminalRemoteOutputSource {
            term: self.backend.term.clone(),
            theme_mode: self.runtime_theme_mode.clone(),
            output_rx: self.remote_output_tx.subscribe(),
        }
    }

    /// Read keyboard flags directly for a native key, e.g. Up on a DECCKM screen uses SS3.
    pub fn tui_key_modes(&self) -> termframe::input::KeyModes {
        termframe::input::KeyModes::from_term_mode(*self.backend.term.lock().mode())
    }

    /// 返回本机字符界面使用的 terminal 输出源。
    ///
    /// 适用场景：`gsdv tui` 绑定 pane。示例：host -> 独立 damage source。
    pub fn tui_output_source(&self) -> TerminalTuiOutputSource {
        TerminalTuiOutputSource {
            term: self.backend.term.clone(),
            theme_mode: self.runtime_theme_mode.clone(),
            output_rx: self.tui_output_tx.subscribe(),
        }
    }

    /// Returns the Agent-change source used by the session JSONL Web stream.
    ///
    /// Example: two Web clients -> cloned receivers share one wakeup sequence.
    pub fn session_source(&self) -> TerminalSessionSource {
        TerminalSessionSource {
            metadata: self.session_metadata.clone(),
            output_rx: self.remote_output_tx.subscribe(),
        }
    }

    /// 开始 remote 独占输出订阅。
    ///
    /// 适用场景：WebSocket 首次连接某个 Agent terminal。例：空闲 -> Some。
    pub fn begin_remote_output_session(&mut self) -> Option<TerminalRemoteSessionControl> {
        if self.remote_session.is_some() {
            return None;
        }
        let session_id = TERMINAL_REMOTE_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        let (disconnect_tx, disconnect_rx) = watch::channel(false);
        self.remote_session = Some(TerminalRemoteSession {
            session_id,
            disconnect_tx,
        });
        Some(TerminalRemoteSessionControl {
            session_id,
            disconnect_rx,
        })
    }

    /// 判断当前 terminal 是否被 remote WebSocket 独占。
    ///
    /// 适用场景：egui 绘制 Agent tab 前决定是否显示占位。例：占用 -> true。
    pub fn remote_output_connected(&self) -> bool {
        self.remote_session.is_some()
    }

    /// 从 egui 抢占 remote WebSocket，并恢复本地 terminal 绘制。
    ///
    /// 适用场景：用户点击占位里的抢占按钮。例：占用 -> 发送断开并清空。
    pub fn disconnect_remote_output_session(&mut self) {
        if let Some(session) = self.remote_session.take() {
            let _ = session.disconnect_tx.send(true);
        }
    }

    /// 清理已结束的 remote WebSocket 占用状态。
    ///
    /// 适用场景：WebSocket 自然断开后回到 AppEvent。例：同 id -> 清空。
    pub fn finish_remote_output_session(&mut self, session_id: u64) {
        if self
            .remote_session
            .as_ref()
            .is_some_and(|session| session.session_id == session_id)
        {
            self.remote_session = None;
        }
    }

    /// 按 remote 浏览器视口同步 agent terminal grid。
    pub fn resize_remote_grid(&mut self, cols: u16, lines: u16) {
        self.backend.resize_cells(cols, lines);
        // 触发条件：remote 页面 resize 改变 terminal grid。
        // 不能等 PTY 输出：纯 resize 可能只改变 reflow 后的可见内容。
        // 防止回归：浏览器已发送尺寸但 WS 订阅迟迟不刷新 snapshot。
        if self.remote_output_tx.receiver_count() > 0 {
            self.remote_output_tx
                .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
        }
        if self.tui_output_tx.receiver_count() > 0 {
            self.tui_output_tx
                .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
        }
    }

    /// 将当前 Web 会话的全屏滚轮交给现有终端输入路径。
    /// 例：当前会话、delta=3、cell=(46,13) -> 在该 TUI pane 上滚三行。
    pub fn scroll_remote(&mut self, session_id: u64, delta: i32, pointer_cell: Option<(u16, u16)>) {
        if self
            .remote_session
            .as_ref()
            .is_none_or(|session| session.session_id != session_id)
        {
            return;
        }
        // 请求排队期间可能退出 TUI 或被桌面抢占。
        // backend 会重新读取 mode，按鼠标报告或 alternate scroll 编码。
        self.backend.scroll_remote(delta, pointer_cell);
    }

    /// 在同进程 TUI 中滚动 terminal，不要求 WebSocket session 所有权。
    ///
    /// 适用场景：`gsdv tui` 鼠标滚轮。例：delta=3 -> 向上滚三行。
    pub fn scroll_direct(&mut self, delta: i32, pointer_cell: Option<(u16, u16)>) {
        self.backend.scroll_remote(delta, pointer_cell);
        if self.tui_output_tx.receiver_count() > 0 {
            self.tui_output_tx
                .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
        }
    }

    /// 在同进程 TUI 中把主鼠标动作发给 terminal，不要求 WebSocket 所有权。
    ///
    /// 适用场景：Helix 点击定位与拖选。示例：`Press, 4, 2` -> PTY 鼠标报告。
    pub fn send_tui_primary_mouse_direct(
        &mut self,
        kind: TerminalTuiMouseKind,
        column: u16,
        row: u16,
    ) {
        self.backend.send_tui_primary_mouse(kind, column, row);
    }

    /// Sends one whitelisted key from the currently owning Web session.
    ///
    /// Example: current session + `Up` -> terminal receives CSI A.
    pub fn send_remote_key(&mut self, session_id: u64, key: TerminalRemoteKey) {
        if self
            .remote_session
            .as_ref()
            .is_none_or(|session| session.session_id != session_id)
        {
            return;
        }
        self.send_remote_key_direct(key);
    }

    /// Sends one whitelisted key without requiring ownership of terminal rendering.
    ///
    /// Example: session-file WebSocket `Up` -> terminal receives CSI A.
    pub fn send_remote_key_direct(&mut self, key: TerminalRemoteKey) {
        match key {
            TerminalRemoteKey::Up => self.write_bytes(b"\x1b[A"),
            TerminalRemoteKey::Down => self.write_bytes(b"\x1b[B"),
            TerminalRemoteKey::Left => self.write_bytes(b"\x1b[D"),
            TerminalRemoteKey::Right => self.write_bytes(b"\x1b[C"),
            TerminalRemoteKey::Enter => self.submit_current_input(),
            TerminalRemoteKey::Escape => self.write_bytes(b"\x1b"),
        }
    }

    pub fn take_abnormal_agent_exit(&mut self) -> Option<AgentProcessExit> {
        self.runtime_state
            .lock()
            .ok()
            .and_then(|mut state| state.abnormal_exit.take())
    }

    pub fn launched_with_resume(&self) -> bool {
        self.launched_with_resume
    }

    pub fn has_exited(&self) -> bool {
        self.runtime_state
            .lock()
            .is_ok_and(|state| state.exited_status.is_some())
    }

    /// 设置该终端是否允许 PTY 输出唤醒 repaint。
    pub fn set_event_repaint_enabled(&self, enabled: bool) {
        self.backend.set_repaint_enabled(enabled);
    }

    /// 更新 terminal runtime 回复 OSC dynamic color query 使用的主题。
    pub fn set_runtime_theme_mode(&self, theme_mode: gui_theme::ThemeMode) {
        if let Ok(mut current) = self.runtime_theme_mode.lock() {
            *current = theme_mode;
        }
    }

    pub fn exited_status_label(&self) -> Option<String> {
        self.runtime_state
            .lock()
            .ok()
            .and_then(|state| state.exited_status.map(exit_status_label))
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        theme_mode: gui_theme::ThemeMode,
        font_size: f32,
        include_input_rect: bool,
        request_focus: bool,
        accept_input: bool,
        shortcut_scope: TerminalInputShortcutScope,
    ) -> Option<TerminalHostUiOutput> {
        let ui_started_at = Instant::now();
        crate::gui::perf_log::count(terminal_host_ui_label(self.kind));
        self.set_runtime_theme_mode(theme_mode);
        // 触发条件：隐藏终端收到 OSC52 后重新进入可见绘制。
        // 不能在这里 drain PTY：绘制路径只能补交 UI clipboard 副作用。
        // 防止回归：PTY 输出风暴借 render 路径卡住 UI。
        self.flush_pending_clipboard_text(ui.ctx());
        if self.has_exited() {
            return None;
        }
        self.font = terminal_font(font_size, self.kind);
        let size = Vec2::new(ui.available_width(), ui.available_height().max(1.0));
        let response = terminal_view(
            ui,
            &mut self.backend,
            size,
            theme_mode,
            self.font.clone(),
            request_focus,
            accept_input,
            &self.workspace_root,
        );
        let clicked_output = if self.kind == TerminalSurfaceKind::Agent && accept_input {
            terminal_output_click(
                &self.backend,
                response.rect,
                &response,
                &self.workspace_root,
                &self.terminal_output_roots,
            )
        } else {
            None
        };
        let output_click_copy_only =
            clicked_output.is_some() && ui.input(|input| input.modifiers.ctrl);
        self.paint_bell_flash(ui, response.rect);
        if request_focus {
            uiloop::egui::keep_focus(&response);
        }
        let copy_has_terminal_selection = self.override_selected_copy_text(ui, &response);
        let mut input_submitted = false;
        if self.kind == TerminalSurfaceKind::Agent
            && std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
            && ui.ctx().input(|input| input.key_pressed(egui::Key::Escape))
        {
            eprintln!(
                "[gsdv][agent-esc][render-surface] host={} request_focus={} has_focus={} accept_input={}",
                self.id(),
                request_focus,
                response.has_focus(),
                accept_input
            );
        }
        // 触发条件：terminal surface 已获得键盘焦点。
        // 不能交给 input runtime 写普通键：terminal focus 会让
        // wants_keyboard_input 为 true，导致英文和控制键被跳过。
        // 防止回归：普通按键不可输入，或 IME 能输入但英文不能输入。
        if accept_input && (request_focus || response.has_focus()) {
            let kitty_keyboard_protocol = self
                .terminal_mode()
                .intersects(TermMode::KITTY_KEYBOARD_PROTOCOL);
            let previous_ime_composing = self.ime_state.composing;
            let (ime_frame_state, bytes) = ui.ctx().input(|input| {
                let ime_frame_state =
                    terminal_ime_frame_state(&input.events, previous_ime_composing);
                terminal_input_info_events(
                    self.kind,
                    &input.events,
                    input.modifiers,
                    kitty_keyboard_protocol,
                    shortcut_scope,
                );
                (
                    ime_frame_state,
                    agent_input_bytes_from_events_with_kitty_protocol(
                        &input.events,
                        input.modifiers,
                        !copy_has_terminal_selection,
                        kitty_keyboard_protocol,
                        Some(shortcut_scope),
                        cfg!(windows) && ime_frame_state.composing_for_keys,
                    ),
                )
            });
            self.ime_state.composing = ime_frame_state.composing_after;
            if self.kind == TerminalSurfaceKind::Agent
                && bytes.contains(&0x1b)
                && std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
            {
                eprintln!(
                    "[gsdv][agent-esc][render-write] host={} kind={:?} kitty={} request_focus={} has_focus={} accept_input={} bytes={:?}",
                    self.id(),
                    self.kind,
                    kitty_keyboard_protocol,
                    request_focus,
                    response.has_focus(),
                    accept_input,
                    bytes
                );
            }
            terminal_input_info_bytes(self.kind, &bytes);
            input_submitted = self.kind == TerminalSurfaceKind::Agent
                && terminal_agent_input_submit_bytes(&bytes);
            if input_submitted {
                crate::gui::perf_log::count("terminal.input_submitted");
            }
            self.write_bytes(&bytes);
            enable_terminal_ime(
                ui,
                &self.backend,
                response.rect,
                ime_frame_state.anchor_extra_cells,
            );
            self.write_ime_commits(ui);
        } else {
            self.ime_state.composing = false;
        }
        let input_rect = (include_input_rect && self.kind == TerminalSurfaceKind::Agent)
            .then(|| terminal_agent_input_rect(&self.backend, response.rect))
            .flatten();
        crate::gui::perf_log::duration_us("terminal.host_ui_us", ui_started_at.elapsed());
        Some(TerminalHostUiOutput {
            response,
            input_rect,
            input_submitted,
            output_click: clicked_output,
            output_click_copy_only,
        })
    }

    /// Paints a short visual flash for terminal bell events.
    fn paint_bell_flash(&mut self, ui: &Ui, rect: Rect) {
        let Some(until) = self
            .runtime_state
            .lock()
            .ok()
            .and_then(|state| state.bell_flash_until)
        else {
            return;
        };
        let now = Instant::now();
        if now >= until {
            if let Ok(mut state) = self.runtime_state.lock() {
                state.bell_flash_until = None;
            }
            return;
        }
        let remaining = until.saturating_duration_since(now);
        let alpha = terminal_bell_flash_alpha(remaining);
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_white_alpha(alpha));
        self.backend.repaint_controller.request_repaint(ui.ctx());
    }

    /// Copies selected text while skipping alacritty wide-cell spacers.
    fn override_selected_copy_text(&mut self, ui: &Ui, response: &egui::Response) -> bool {
        if !response.has_focus() || !terminal_selection_copy_requested(ui) {
            return false;
        }
        let term = self.backend.term.lock();
        let Some(range) = term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&term))
        else {
            return false;
        };

        let mut text = String::new();
        let mut current_line = None;
        for indexed in term.grid().display_iter() {
            if !range.contains(indexed.point) {
                continue;
            }
            if indexed
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            if current_line.is_some_and(|line| line != indexed.point.line) {
                trim_trailing_spaces(&mut text);
                text.push('\n');
            }
            current_line = Some(indexed.point.line);
            text.push(indexed.c);
        }

        trim_trailing_spaces(&mut text);
        if !text.is_empty() {
            ui.ctx().copy_text(text);
            return true;
        }
        false
    }

    /// Release startup input once the native CLI owns its line discipline. Example: Enter + first text in one batch.
    pub(super) fn flush_node_input(&mut self) -> bool {
        #[cfg(unix)]
        if let Some(file) = &self.backend.startup_tty {
            if !node_tty_ready(file) {
                return false;
            }
            self.backend.startup_tty = None;
        }
        for input in std::mem::take(&mut self.startup_input) {
            match input {
                NodeTerminalInput::Bytes(bytes) => self.backend.write_bytes(bytes),
                NodeTerminalInput::Paste(text) => self.paste_text(&text),
            }
        }
        true
    }
    pub fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if !self.flush_node_input() {
            self.startup_input
                .push(NodeTerminalInput::Paste(text.to_owned()));
            return;
        }
        if self.terminal_mode().contains(TermMode::BRACKETED_PASTE) {
            let mut bytes = Vec::with_capacity(text.len() + 12);
            bytes.extend_from_slice(b"\x1b[200~");
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
            self.write_bytes(&bytes);
        } else {
            self.write_bytes(text.as_bytes());
        }
    }

    /// 返回当前 Agent composer 里可见的输入草稿。
    pub fn agent_input_text_snapshot(&self) -> Option<String> {
        if self.kind != TerminalSurfaceKind::Agent {
            return None;
        }
        terminal_agent_input_text_snapshot(&self.backend)
    }

    /// Replaces the active Agent composer text with a prepared value.
    pub fn replace_agent_input_text(&mut self, text: &str, clear_existing: bool) {
        if self.kind != TerminalSurfaceKind::Agent || text.is_empty() {
            return;
        }
        if clear_existing {
            // 触发条件：把 AI 翻译结果应用回 Codex composer。
            // 不能用 Ctrl+A/K 组合猜多行编辑状态：Codex 有专门的
            // clear_for_ctrl_c 路径，会把当前草稿完整清掉并入历史。
            // 防止回归：多行草稿只删一行，导致翻译结果和原文混在一起。
            self.write_bytes(b"\x03");
        }
        self.paste_text(text);
    }

    /// Rewrites text around existing Codex image placeholders without deleting them.
    pub fn replace_agent_input_text_preserving_images(
        &mut self,
        source_text: &str,
        target_text: &str,
    ) -> bool {
        if self.kind != TerminalSurfaceKind::Agent || target_text.is_empty() {
            return false;
        }
        let Some(source) = image_placeholder_segments(source_text) else {
            return false;
        };
        let Some(target) = image_placeholder_segments(target_text) else {
            return false;
        };
        if source.placeholders != target.placeholders {
            return false;
        }
        let bytes = rewrite_text_preserving_placeholders_bytes(&source.texts, &target.texts);
        if bytes.is_empty() {
            return false;
        }
        self.write_bytes(&bytes);
        true
    }

    /// 提交当前 terminal 应用里的输入草稿。
    pub fn submit_current_input(&mut self) {
        crate::gui::perf_log::count("terminal.submit_current_input");
        // 触发条件：Codex TUI 启用 kitty 增强键盘协议后需要区分
        // Enter 和 Ctrl+M。
        // 不能直接写 \r：新版 keymap 会把 Ctrl+M 当成插入换行。
        // 防止右键快捷回复只变成“文字 + 换行”而没有发起请求。
        if self
            .terminal_mode()
            .intersects(TermMode::KITTY_KEYBOARD_PROTOCOL)
        {
            self.write_bytes(b"\x1b[13u");
        } else {
            self.write_bytes(b"\r");
        }
    }

    /// 返回 Agent 是否已进入可接收远程输入的界面。
    ///
    /// Example: Codex resume loading -> false; visible composer -> true.
    pub fn ready_for_remote_input(&self) -> bool {
        if self.kind != TerminalSurfaceKind::Agent {
            return false;
        }
        let agent_kind = self
            .session_metadata
            .lock()
            .map(|metadata| metadata.agent_kind)
            .unwrap_or_else(|error| error.into_inner().agent_kind);
        agent_kind != AgentKind::Codex || terminal_agent_composer_ready(&self.backend)
    }

    /// 原子写入远程文本及提交键，避免冷启动时文本和 Enter 被拆开处理。
    ///
    /// Example: `"hello"` -> bracketed paste bytes followed by Codex Enter bytes.
    pub fn submit_remote_text(&mut self, text: &str) -> Result<(), String> {
        if self.kind != TerminalSurfaceKind::Agent {
            return Err("terminal is not an agent".to_string());
        }
        if text.is_empty() {
            return Ok(());
        }
        let mode = self.terminal_mode();
        let mut bytes = Vec::with_capacity(text.len() + 20);
        if mode.contains(TermMode::BRACKETED_PASTE) {
            bytes.extend_from_slice(b"\x1b[200~");
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
        } else {
            bytes.extend_from_slice(text.as_bytes());
        }
        if mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL) {
            bytes.extend_from_slice(b"\x1b[13u");
        } else {
            bytes.push(b'\r');
        }
        self.backend.try_write_bytes(bytes)
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if !self.flush_node_input() {
            self.startup_input
                .push(NodeTerminalInput::Bytes(bytes.to_vec()));
            return;
        }
        self.backend.write_bytes(bytes.to_vec());
    }

    /// 返回子进程是否已开启 kitty keyboard protocol。
    pub fn kitty_keyboard_protocol_enabled(&self) -> bool {
        self.terminal_mode()
            .intersects(TermMode::KITTY_KEYBOARD_PROTOCOL)
    }

    /// 返回当前子进程声明的 terminal 输入模式。
    fn terminal_mode(&self) -> TermMode {
        *self.backend.term.lock().mode()
    }

    pub fn request_graceful_exit(&mut self) {
        self.backend.write_bytes(vec![0x03]);
    }

    /// 立即关闭 PTY runtime，由底层 PTY drop 终止对应子进程。
    ///
    /// 适用场景：用户从 Agent tab 主动停止进程。示例：运行中 -> stopped。
    pub fn stop_process(&mut self) {
        self.backend.shutdown();
    }

    /// 终端重新可见时写入延迟的 OSC52 剪贴板文本。
    fn flush_pending_clipboard_text(&mut self, ctx: &egui::Context) {
        let pending = self
            .runtime_state
            .lock()
            .ok()
            .and_then(|mut state| state.pending_clipboard_text.take());
        if let Some((clipboard_type, text)) = pending
            && set_terminal_clipboard_text(clipboard_type, &text).is_err()
            && clipboard_type == term::ClipboardType::Clipboard
        {
            ctx.copy_text(text);
        }
    }

    fn write_ime_commits(&mut self, ui: &Ui) {
        let commits = ui
            .ctx()
            .input(|input| ime_commit_texts_without_text_duplicates(&input.events));
        for text in commits {
            self.backend.write_bytes(text.into_bytes());
        }
    }
}

/// terminal runtime drainer 需要持有的跨任务资源。
struct TerminalRuntimeDrainer {
    /// terminal host 稳定 id。
    id: u64,
    /// terminal surface 类型，用于判断 Agent 异常退出。
    kind: TerminalSurfaceKind,
    /// 启动命令摘要。
    command: String,
    /// resume 启动时绑定的 session id。
    launched_session_id: Option<String>,
    /// alacritty event proxy 写入的原始 PTY event 队列。
    events: UnboundedReceiver<(u64, PtyEvent)>,
    /// alacritty emulator 状态，用于 OSC color query。
    ///
    /// 必须是 `Weak`：`Term` 持有 event proxy，proxy 持有 `events` 的发送端。drainer 若持有
    /// `Arc<Term>`，host 关闭后 channel 永远不会关闭，drainer 协程连同整个 `Term`（含
    /// scrollback）和 event loop 的 kqueue/epoll fd 一起泄漏——每关一个 workspace/agent 漏一份。
    term: std::sync::Weak<FairMutex<Term<TerminalEventProxy>>>,
    /// 写入 alacritty event loop 的消息发送端。
    notifier: alacritty_terminal::event_loop::EventLoopSender,
    /// 最新 terminal 尺寸。
    runtime_size: Arc<Mutex<TerminalSize>>,
    /// drainer 写入、UI 读取的共享状态。
    runtime_state: Arc<Mutex<TerminalRuntimeState>>,
    /// 最新 UI 主题。
    runtime_theme_mode: Arc<Mutex<gui_theme::ThemeMode>>,
    /// 向 AppEvent 队列投递轻量通知的出口。
    event_sink: TerminalRuntimeEventSink,
}

/// 启动 terminal 自有 runtime drainer 协程。
///
/// 触发条件：alacritty reader 线程产生原始 PTY event。
/// 不能交给 AppEvent drain：原始 PTY event 是 terminal 内部协议事件，
/// 可能高频且包含 clipboard/color/size 回复等业务细节。
/// 防止回归：AppEvent 里一个事件继续套一层全 host PTY 批处理。
fn spawn_terminal_runtime_drainer(runtime_handle: Handle, drainer: TerminalRuntimeDrainer) {
    runtime_handle.spawn(drain_terminal_runtime_events_owned(drainer));
}

/// 在 terminal runtime 协程内顺序消费原始 PTY event。
async fn drain_terminal_runtime_events_owned(mut drainer: TerminalRuntimeDrainer) {
    while let Some((_id, event)) = drainer.events.recv().await {
        handle_terminal_runtime_event(&drainer, event);
    }
}

/// 处理单个原始 PTY event，并只向 AppEvent 投递粗粒度 UI 通知。
fn handle_terminal_runtime_event(drainer: &TerminalRuntimeDrainer, event: PtyEvent) {
    if drainer.kind == TerminalSurfaceKind::Agent
        && std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
    {
        eprintln!(
            "[gsdv][agent-esc][runtime-drainer] id={} kind={:?} pty_event={}",
            drainer.id,
            drainer.kind,
            pty_event_kind(&event)
        );
    }
    match event {
        PtyEvent::Wakeup => {
            crate::gui::perf_log::count("terminal.drain.wakeup");
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Output);
        }
        PtyEvent::ColorRequest(index, formatter) => {
            let mode = drainer
                .runtime_theme_mode
                .lock()
                .map(|mode| *mode)
                .unwrap_or(gui_theme::ThemeMode::Dark);
            if let Some(term) = drainer.term.upgrade()
                && let Some(response) = terminal_color_response(&term, index, &*formatter, mode)
            {
                Notifier(drainer.notifier.clone()).notify(response.into_bytes());
            } else {
                record_unhandled_pty_event("ColorRequest");
            }
        }
        PtyEvent::PtyWrite(text) => {
            Notifier(drainer.notifier.clone()).notify(text.into_bytes());
        }
        PtyEvent::ClipboardStore(clipboard_type, text) => {
            // 触发条件：Agent 通过 OSC52 请求写系统剪贴板。
            // 不能忽略该事件：alacritty_terminal 只解析协议，
            // 真正写剪贴板必须由宿主完成。
            // 防止 Agent 内部复制操作看似成功但剪贴板为空。
            if set_terminal_clipboard_text(clipboard_type, &text).is_err() {
                if let Ok(mut state) = drainer.runtime_state.lock() {
                    state.pending_clipboard_text = Some((clipboard_type, text));
                }
                emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Repaint);
            }
        }
        PtyEvent::ClipboardLoad(clipboard_type, formatter) => {
            let text = terminal_clipboard_text(clipboard_type).unwrap_or_default();
            Notifier(drainer.notifier.clone()).notify(formatter(&text).into_bytes());
        }
        PtyEvent::TextAreaSizeRequest(formatter) => {
            let size = drainer
                .runtime_size
                .lock()
                .map(|size| *size)
                .unwrap_or_default();
            Notifier(drainer.notifier.clone()).notify(formatter(size.into()).into_bytes());
        }
        PtyEvent::ChildExit(status) => {
            if let Ok(mut state) = drainer.runtime_state.lock() {
                state.exited_status = Some(status);
                if drainer.kind == TerminalSurfaceKind::Agent && status != 0 {
                    state.abnormal_exit = Some(AgentProcessExit {
                        command: drainer.command.clone(),
                        status: exit_status_label(status),
                        session_id: drainer.launched_session_id.clone(),
                    });
                }
            }
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::StateChanged);
        }
        PtyEvent::Title(title) => {
            if let Ok(mut state) = drainer.runtime_state.lock() {
                state.terminal_title = (!title.is_empty()).then_some(title);
            }
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::StateChanged);
        }
        PtyEvent::ResetTitle => {
            if let Ok(mut state) = drainer.runtime_state.lock() {
                state.terminal_title = None;
            }
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::StateChanged);
        }
        PtyEvent::Bell => {
            if let Ok(mut state) = drainer.runtime_state.lock() {
                state.bell_flash_until = Some(Instant::now() + TERMINAL_BELL_FLASH_DURATION);
            }
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Repaint);
        }
        PtyEvent::MouseCursorDirty | PtyEvent::CursorBlinkingChange => {
            crate::gui::perf_log::count("terminal.drain.repaint_only");
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Repaint);
        }
        other => {
            record_unhandled_pty_event(pty_event_kind(&other));
        }
    }
}

/// 投递 terminal 粗粒度 UI 通知。
fn emit_terminal_runtime_event(drainer: &TerminalRuntimeDrainer, kind: TerminalRuntimeEventKind) {
    (drainer.event_sink)(TerminalRuntimeEvent {
        id: drainer.id,
        kind,
    });
}

/// Builds an OSC color-query response using alacritty's formatter.
fn terminal_color_response(
    term: &Arc<FairMutex<Term<TerminalEventProxy>>>,
    index: usize,
    formatter: &(dyn Fn(Rgb) -> String + Sync + Send + 'static),
    mode: gui_theme::ThemeMode,
) -> Option<String> {
    let term = term.lock();
    let content = term.renderable_content();
    terminal_query_rgb(index, content.colors, mode).map(formatter)
}

/// 记录未知 PTY 事件类型，适用于 drain 中的轻量去重。
fn record_unhandled_pty_event(kind: &str) {
    if let Ok(mut events) = UNHANDLED_PTY_EVENTS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
    {
        let _ = events.insert(pty_event_kind_name(kind));
    }
}

/// 返回静态事件名，避免 drain 路径分配或写磁盘。
fn pty_event_kind_name(kind: &str) -> &'static str {
    match kind {
        "MouseCursorDirty" => "MouseCursorDirty",
        "Title" => "Title",
        "ResetTitle" => "ResetTitle",
        "ClipboardStore" => "ClipboardStore",
        "ClipboardLoad" => "ClipboardLoad",
        "ColorRequest" => "ColorRequest",
        "PtyWrite" => "PtyWrite",
        "TextAreaSizeRequest" => "TextAreaSizeRequest",
        "CursorBlinkingChange" => "CursorBlinkingChange",
        "Wakeup" => "Wakeup",
        "Bell" => "Bell",
        "Exit" => "Exit",
        "ChildExit" => "ChildExit",
        _ => "Unknown",
    }
}

/// 返回未知 PTY 日志使用的稳定事件名。
fn pty_event_kind(event: &PtyEvent) -> &'static str {
    match event {
        PtyEvent::MouseCursorDirty => "MouseCursorDirty",
        PtyEvent::Title(_) => "Title",
        PtyEvent::ResetTitle => "ResetTitle",
        PtyEvent::ClipboardStore(_, _) => "ClipboardStore",
        PtyEvent::ClipboardLoad(_, _) => "ClipboardLoad",
        PtyEvent::ColorRequest(_, _) => "ColorRequest",
        PtyEvent::PtyWrite(_) => "PtyWrite",
        PtyEvent::TextAreaSizeRequest(_) => "TextAreaSizeRequest",
        PtyEvent::CursorBlinkingChange => "CursorBlinkingChange",
        PtyEvent::Wakeup => "Wakeup",
        PtyEvent::Bell => "Bell",
        PtyEvent::Exit => "Exit",
        PtyEvent::ChildExit(_) => "ChildExit",
    }
}

/// Reads text for terminal clipboard query events.
fn terminal_clipboard_text(clipboard_type: term::ClipboardType) -> Result<String, arboard::Error> {
    let mut clipboard = arboard::Clipboard::new()?;
    terminal_clipboard_get_text(&mut clipboard, clipboard_type)
}

/// Reads the requested Linux clipboard selection.
#[cfg(target_os = "linux")]
fn terminal_clipboard_get_text(
    clipboard: &mut arboard::Clipboard,
    clipboard_type: term::ClipboardType,
) -> Result<String, arboard::Error> {
    use arboard::GetExtLinux;

    let selection = linux_clipboard_kind(clipboard_type);
    clipboard.get().clipboard(selection).text()
}

/// Reads the platform clipboard for non-Linux terminals.
#[cfg(not(target_os = "linux"))]
fn terminal_clipboard_get_text(
    clipboard: &mut arboard::Clipboard,
    _clipboard_type: term::ClipboardType,
) -> Result<String, arboard::Error> {
    clipboard.get_text()
}

/// Writes OSC52 clipboard-store text to the platform clipboard.
fn set_terminal_clipboard_text(
    clipboard_type: term::ClipboardType,
    text: &str,
) -> Result<(), arboard::Error> {
    let mut clipboard = arboard::Clipboard::new()?;
    terminal_clipboard_set_text(&mut clipboard, clipboard_type, text)
}

/// Writes text to the requested Linux clipboard selection.
#[cfg(target_os = "linux")]
fn terminal_clipboard_set_text(
    clipboard: &mut arboard::Clipboard,
    clipboard_type: term::ClipboardType,
    text: &str,
) -> Result<(), arboard::Error> {
    use arboard::SetExtLinux;

    let selection = linux_clipboard_kind(clipboard_type);
    clipboard.set().clipboard(selection).text(text.to_owned())
}

/// Writes text to the platform clipboard for non-Linux terminals.
#[cfg(not(target_os = "linux"))]
fn terminal_clipboard_set_text(
    clipboard: &mut arboard::Clipboard,
    _clipboard_type: term::ClipboardType,
    text: &str,
) -> Result<(), arboard::Error> {
    clipboard.set_text(text)
}

/// Maps alacritty clipboard types to Linux clipboard selections.
#[cfg(target_os = "linux")]
fn linux_clipboard_kind(clipboard_type: term::ClipboardType) -> arboard::LinuxClipboardKind {
    match clipboard_type {
        term::ClipboardType::Clipboard => arboard::LinuxClipboardKind::Clipboard,
        term::ClipboardType::Selection => arboard::LinuxClipboardKind::Primary,
    }
}

/// Converts egui keyboard events into bytes expected by terminal apps.
pub fn agent_input_bytes_from_events(
    events: &[Event],
    active_modifiers: Modifiers,
    copy_event_can_interrupt: bool,
) -> Vec<u8> {
    agent_input_bytes_from_events_with_kitty_protocol(
        events,
        active_modifiers,
        copy_event_can_interrupt,
        false,
        None,
        false,
    )
}

/// Converts egui keyboard events using negotiated kitty keyboard support.
pub(super) fn agent_input_bytes_from_events_with_kitty_protocol(
    events: &[Event],
    active_modifiers: Modifiers,
    copy_event_can_interrupt: bool,
    kitty_keyboard_protocol: bool,
    app_shortcut_scope: Option<TerminalInputShortcutScope>,
    suppress_ime_editing_keys: bool,
) -> Vec<u8> {
    let suppress_shortcut_text =
        active_modifiers.mac_cmd || active_modifiers.alt || active_modifiers.ctrl;
    let mut bytes = Vec::new();
    for event in events {
        match event {
            Event::Text(text) if !suppress_shortcut_text => {
                bytes.extend_from_slice(text.as_bytes());
            }
            Event::Paste(text) => {
                bytes.extend_from_slice(text.as_bytes());
            }
            Event::Copy
                if copy_event_should_interrupt(active_modifiers, copy_event_can_interrupt) =>
            {
                bytes.push(0x03);
            }
            Event::Copy => {}
            Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } => {
                if suppress_ime_editing_keys && ime_composition_control_key_event(*key, *modifiers)
                {
                    continue;
                }
                if copy_key_event_should_interrupt(*key, *modifiers, copy_event_can_interrupt) {
                    bytes.push(0x03);
                } else if terminal_copy_key_event(*key, *modifiers)
                    || app_shortcut_scope.is_some_and(|scope| {
                        app_reserved_terminal_key_event(*key, *physical_key, *modifiers, scope)
                    })
                {
                    continue;
                } else if let Some(sequence) =
                    kitty_super_key_event_sequence(*key, *modifiers, kitty_keyboard_protocol)
                {
                    bytes.extend_from_slice(sequence.as_bytes());
                } else if let Some(sequence) =
                    kitty_plain_key_event_sequence(*key, *modifiers, kitty_keyboard_protocol)
                {
                    bytes.extend_from_slice(sequence.as_bytes());
                } else if let Some(sequence) = kitty_modified_printable_key_event_sequence(
                    *key,
                    *modifiers,
                    kitty_keyboard_protocol,
                ) {
                    bytes.extend_from_slice(sequence.as_bytes());
                } else if let Some(sequence) = meta_key_event_sequence(*key, *modifiers) {
                    bytes.extend_from_slice(&sequence);
                } else if let Some(byte) = control_key_byte(*key, *modifiers) {
                    bytes.push(byte);
                } else if suppress_shortcut_text {
                    continue;
                } else if let Some(sequence) = key_event_sequence(*key, *modifiers) {
                    bytes.extend_from_slice(sequence.as_bytes());
                }
            }
            _ => {}
        }
    }
    bytes
}

/// 判断按键是否应在 IME 组合态交给输入法消费。
///
/// 适用场景：Windows 中文输入候选态按 Backspace/Enter/方向键。
/// 示例：`Backspace` -> true，`Ctrl+C` -> false。
fn ime_composition_control_key_event(key: Key, modifiers: Modifiers) -> bool {
    if modifiers.ctrl || modifiers.alt || modifiers.mac_cmd || modifiers.command {
        return false;
    }
    matches!(
        key,
        Key::Backspace
            | Key::Delete
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Enter
            | Key::Escape
            | Key::Tab
            | Key::Space
    )
}

/// 编码 kitty keyboard protocol 下带 Alt/Ctrl 的可打印键。
fn kitty_modified_printable_key_event_sequence(
    key: Key,
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
) -> Option<String> {
    if !kitty_keyboard_protocol || modifiers.mac_cmd || (!modifiers.alt && !modifiers.ctrl) {
        return None;
    }
    let byte = printable_key_byte(key, modifiers.shift)?;
    let modifier = kitty_modifier_parameter(modifiers)?;
    Some(format!("\x1b[{};{}u", byte, modifier))
}

/// 返回 kitty CSI-u 修饰键参数。
fn kitty_modifier_parameter(modifiers: Modifiers) -> Option<u8> {
    let mut parameter = 1;
    if modifiers.shift {
        parameter += 1;
    }
    if modifiers.alt {
        parameter += 2;
    }
    if modifiers.ctrl {
        parameter += 4;
    }
    (parameter > 1).then_some(parameter)
}

/// 编码 kitty 协议下的 Super/Cmd 可打印键。
fn kitty_super_key_event_sequence(
    key: Key,
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
) -> Option<String> {
    if !kitty_keyboard_protocol || !modifiers.mac_cmd || modifiers.ctrl || modifiers.alt {
        return None;
    }
    // 触发条件：Helix/Codex 等 TUI 已启用 kitty keyboard protocol。
    // 不能只白名单少量 Cmd 组合：Helix drawer 是完整 TUI surface。
    // 防止回归：Cmd+D 等普通可打印组合被 app suppress 后丢失。
    let byte = printable_key_byte(key, modifiers.shift)?;
    Some(format!("\x1b[{};9u", byte))
}

/// 编码 kitty keyboard protocol 下的基础控制键。
fn kitty_plain_key_event_sequence(
    key: Key,
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
) -> Option<&'static str> {
    if !kitty_keyboard_protocol
        || modifiers.command
        || modifiers.mac_cmd
        || modifiers.ctrl
        || modifiers.alt
        || modifiers.shift
    {
        return None;
    }
    // 触发条件：Codex 通过 crossterm 开启 kitty keyboard protocol。
    // 不能继续写裸 \r/\x1b：增强模式下要区分控制字符和按键。
    // 防止回归：Esc 中断后，Enter 只换行或输入看起来卡死。
    match key {
        Key::Enter => Some("\x1b[13u"),
        Key::Escape => Some("\x1b[27u"),
        _ => None,
    }
}

/// Detects terminal copy key chords that must not reach the child process.
fn terminal_copy_key_event(key: Key, modifiers: Modifiers) -> bool {
    key == Key::C && modifiers.ctrl && modifiers.shift && !modifiers.mac_cmd && !modifiers.alt
}

/// Detects Copy events that should reach Codex as Ctrl+C.
fn copy_event_should_interrupt(modifiers: Modifiers, copy_event_can_interrupt: bool) -> bool {
    if !copy_event_can_interrupt {
        return false;
    }
    if modifiers.shift || modifiers.alt {
        return false;
    }
    // 触发条件：平台把 Ctrl/Cmd+C 上报为 Event::Copy。
    // 不能把无修饰键 Copy 当中断：Ctrl+R 搜索中普通 c
    // 可能被折成 Copy，误发 ETX 会直接取消搜索。
    // 防止回归：普通输入 c 被显示成 ^C。
    modifiers.ctrl || modifiers.mac_cmd || modifiers.command
}

/// Detects copy key events that should reach Codex as Ctrl+C.
fn copy_key_event_should_interrupt(
    key: Key,
    modifiers: Modifiers,
    copy_event_can_interrupt: bool,
) -> bool {
    key == Key::C && copy_event_should_interrupt(modifiers, copy_event_can_interrupt)
}

/// Detects app-owned shortcuts that must not be sent to terminal children.
fn app_reserved_terminal_key_event(
    key: Key,
    physical_key: Option<Key>,
    modifiers: Modifiers,
    scope: TerminalInputShortcutScope,
) -> bool {
    let command_or_alt = terminal_command_or_alt_shortcut_modifier(modifiers);
    match scope {
        TerminalInputShortcutScope::WorkspaceDrawerSurface => {
            workspace_terminal_drawer_reserved_key(key, physical_key, modifiers)
        }
        TerminalInputShortcutScope::HelixDrawerSurface => {
            reviewer_helix_drawer_reserved_key(key, physical_key, modifiers)
        }
        TerminalInputShortcutScope::AgentSurfaceWithPanel => {
            live_panel_reserved_key(key, modifiers)
                || app_reserved_terminal_key_event(
                    key,
                    physical_key,
                    modifiers,
                    TerminalInputShortcutScope::AgentSurface,
                )
        }
        TerminalInputShortcutScope::AgentSurface => {
            workspace_terminal_drawer_reserved_key(key, physical_key, modifiers)
                || (command_or_alt && matches_physical_or_logical_key(key, physical_key, Key::K))
                || (command_or_alt && matches_physical_or_logical_key(key, physical_key, Key::M))
                || (command_or_alt && matches_physical_or_logical_key(key, physical_key, Key::N))
                || (command_or_alt && matches_physical_or_logical_key(key, physical_key, Key::R))
                || (modifiers.command
                    && matches_physical_or_logical_key(key, physical_key, Key::Enter))
                || agent_slot_reserved_key(key, physical_key, modifiers)
                || workspace_cycle_reserved_key(key, physical_key, modifiers)
        }
    }
}

/// Live Panel 快捷键：无 Cmd / Ctrl / Alt 的 F3、F4、F6（Shift+F6 反向切换）。
fn live_panel_reserved_key(key: Key, modifiers: Modifiers) -> bool {
    !modifiers.command
        && !modifiers.ctrl
        && !modifiers.alt
        && matches!(key, Key::F3 | Key::F4 | Key::F6)
}

/// 检测 workspace terminal 抽屉归 app 处理的快捷键。
fn workspace_terminal_drawer_reserved_key(
    key: Key,
    physical_key: Option<Key>,
    modifiers: Modifiers,
) -> bool {
    let command_or_alt = terminal_command_or_alt_shortcut_modifier(modifiers);
    command_or_alt
        && (matches_physical_or_logical_key(key, physical_key, Key::T)
            || matches_physical_or_logical_key(key, physical_key, Key::W))
}

/// 检测 Helix 抽屉归 app 处理的快捷键。
fn reviewer_helix_drawer_reserved_key(
    key: Key,
    physical_key: Option<Key>,
    modifiers: Modifiers,
) -> bool {
    terminal_command_or_alt_shortcut_modifier(modifiers)
        && matches_physical_or_logical_key(key, physical_key, Key::X)
}

/// Detects Cmd/Alt number shortcuts reserved for agent slot selection.
fn agent_slot_reserved_key(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> bool {
    if modifiers.ctrl || !(modifiers.alt || modifiers.mac_cmd || modifiers.command) {
        return false;
    }
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
        .into_iter()
        .any(|reserved| matches_physical_or_logical_key(key, physical_key, reserved))
}

/// Detects workspace cycle shortcuts that should stay in app routing.
fn workspace_cycle_reserved_key(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> bool {
    let ctrl_workspace = (modifiers.ctrl || modifiers.command)
        && !modifiers.shift
        && !modifiers.alt
        && !modifiers.mac_cmd;
    if ctrl_workspace
        && (matches_physical_or_logical_key(key, physical_key, Key::Backtick)
            || matches_physical_or_logical_key(key, physical_key, Key::Num1))
    {
        return true;
    }
    // 触发条件：不同键盘布局把 Cmd/Alt+数字行报成符号键。
    // 不能只看 logical key：app 快捷键解析会用 physical key 兜底。
    // 防止回归：终端先收到 ESC+符号，app 后续才切 workspace。
    terminal_command_or_alt_shortcut_modifier(modifiers)
        && physical_key == Some(Key::Num1)
        && key != Key::Num1
}

/// Checks app-owned Cmd/Alt terminal shortcuts without accepting Ctrl-as-command.
fn terminal_command_or_alt_shortcut_modifier(modifiers: Modifiers) -> bool {
    !modifiers.ctrl && (modifiers.alt || modifiers.mac_cmd || modifiers.command)
}

/// Checks a key using both egui logical and physical key data.
fn matches_physical_or_logical_key(key: Key, physical_key: Option<Key>, expected: Key) -> bool {
    key == expected || physical_key == Some(expected)
}

#[derive(Debug, Clone)]
struct TerminalPointerInput {
    modifiers: Modifiers,
    pointer_pos: Option<Pos2>,
    primary_down: bool,
    secondary_down: bool,
    middle_down: bool,
}

fn terminal_mouse_input_bytes(
    events: &[Event],
    input: &TerminalPointerInput,
    rect: Rect,
    size: TerminalSize,
    mode: TermMode,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    for event in events {
        match event {
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } if rect.contains(*pos) => {
                let Some(button_code) = terminal_mouse_button_code(*button) else {
                    continue;
                };
                let event_code = if *pressed { button_code } else { 3 };
                terminal_mouse_report(&mut bytes, event_code, *pos, *modifiers, rect, size, mode);
            }
            Event::PointerMoved(pos) if rect.contains(*pos) => {
                let Some(button_code) = terminal_mouse_motion_button_code(input, mode) else {
                    continue;
                };
                terminal_mouse_report(
                    &mut bytes,
                    button_code | 32,
                    *pos,
                    input.modifiers,
                    rect,
                    size,
                    mode,
                );
            }
            Event::MouseWheel {
                delta, modifiers, ..
            } if delta.y != 0.0 => {
                let Some(pos) = input.pointer_pos.filter(|pos| rect.contains(*pos)) else {
                    continue;
                };
                let event_code = if delta.y > 0.0 { 64 } else { 65 };
                terminal_mouse_report(&mut bytes, event_code, pos, *modifiers, rect, size, mode);
            }
            _ => {}
        }
    }
    bytes
}

fn terminal_mouse_motion_button_code(input: &TerminalPointerInput, mode: TermMode) -> Option<u8> {
    if mode.contains(TermMode::MOUSE_MOTION) {
        if input.primary_down {
            return Some(0);
        }
        if input.middle_down {
            return Some(1);
        }
        if input.secondary_down {
            return Some(2);
        }
        return Some(3);
    }
    if !mode.contains(TermMode::MOUSE_DRAG) {
        return None;
    }
    if input.primary_down {
        Some(0)
    } else if input.middle_down {
        Some(1)
    } else if input.secondary_down {
        Some(2)
    } else {
        None
    }
}

fn terminal_mouse_button_code(button: PointerButton) -> Option<u8> {
    match button {
        PointerButton::Primary => Some(0),
        PointerButton::Middle => Some(1),
        PointerButton::Secondary => Some(2),
        PointerButton::Extra1 | PointerButton::Extra2 => None,
    }
}

fn terminal_mouse_report(
    bytes: &mut Vec<u8>,
    event_code: u8,
    pos: Pos2,
    modifiers: Modifiers,
    rect: Rect,
    size: TerminalSize,
    mode: TermMode,
) {
    let event_code = event_code | terminal_mouse_modifier_bits(modifiers);
    let (col, line) = terminal_mouse_position(pos, rect, size);
    terminal_mouse_report_at_cell(bytes, event_code, col, line, mode);
}

/// Encodes one terminal mouse report at a resolved one-based cell position.
/// Example: SGR wheel-up at column 10, row 5 -> ESC [ < 64 ; 10 ; 5 M.
fn terminal_mouse_report_at_cell(
    bytes: &mut Vec<u8>,
    event_code: u8,
    col: usize,
    line: usize,
    mode: TermMode,
) {
    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if event_code & 3 == 3 { 'm' } else { 'M' };
        bytes.extend_from_slice(
            format!("\x1b[<{};{};{}{}", event_code, col, line, suffix).as_bytes(),
        );
    } else {
        bytes.extend_from_slice(b"\x1b[M");
        bytes.push(event_code.saturating_add(32));
        bytes.push((col as u8).saturating_add(32));
        bytes.push((line as u8).saturating_add(32));
    }
}

fn terminal_mouse_modifier_bits(modifiers: Modifiers) -> u8 {
    let mut bits = 0;
    if modifiers.shift {
        bits |= 4;
    }
    if modifiers.alt {
        bits |= 8;
    }
    if modifiers.ctrl {
        bits |= 16;
    }
    bits
}

fn terminal_mouse_position(pos: Pos2, rect: Rect, size: TerminalSize) -> (usize, usize) {
    let x = (pos.x - rect.left()).max(0.0);
    let y = (pos.y - rect.top()).max(0.0);
    let col = ((x / size.cell_width).floor() as usize + 1).min(size.cols as usize);
    let line = ((y / size.cell_height).floor() as usize + 1).min(size.lines as usize);
    (col.max(1), line.max(1))
}

/// 编码传统终端控制键，供未被快捷键和 kitty 专用路径处理的按键使用。
///
/// 示例：`Shift+Left` -> `ESC[1;2D`，`Left` -> `ESC[D`。
fn key_event_sequence(key: Key, modifiers: Modifiers) -> Option<&'static str> {
    if modifiers.mac_cmd {
        return None;
    }
    match key {
        Key::Enter => Some("\r"),
        Key::Tab => Some("\t"),
        Key::Backspace => Some("\x7f"),
        Key::Escape => Some("\x1b"),
        // Codex 用 Shift+Left 打开 queued follow-up input；裸 Left 会丢失修饰键。
        // 仅处理纯 Shift，避免改变 App 已保留或尚未定义的组合键行为。
        Key::ArrowLeft
            if modifiers.shift
                && !modifiers.ctrl
                && !modifiers.alt
                && !modifiers.command
                && !modifiers.mac_cmd =>
        {
            Some("\x1b[1;2D")
        }
        Key::ArrowUp => Some("\x1b[A"),
        Key::ArrowDown => Some("\x1b[B"),
        Key::ArrowRight => Some("\x1b[C"),
        Key::ArrowLeft => Some("\x1b[D"),
        Key::Home => Some("\x1b[H"),
        Key::End => Some("\x1b[F"),
        Key::Insert => Some("\x1b[2~"),
        Key::Delete => Some("\x1b[3~"),
        Key::PageUp => Some("\x1b[5~"),
        Key::PageDown => Some("\x1b[6~"),
        _ => None,
    }
}

fn meta_key_event_sequence(key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
    if !modifiers.alt || modifiers.ctrl || modifiers.mac_cmd {
        return None;
    }
    let byte = printable_key_byte(key, modifiers.shift)?;
    Some(vec![0x1b, byte])
}

fn printable_key_byte(key: Key, shift: bool) -> Option<u8> {
    let byte = match key {
        Key::Space => b' ',
        Key::A => letter_byte(b'a', shift),
        Key::B => letter_byte(b'b', shift),
        Key::C => letter_byte(b'c', shift),
        Key::D => letter_byte(b'd', shift),
        Key::E => letter_byte(b'e', shift),
        Key::F => letter_byte(b'f', shift),
        Key::G => letter_byte(b'g', shift),
        Key::H => letter_byte(b'h', shift),
        Key::I => letter_byte(b'i', shift),
        Key::J => letter_byte(b'j', shift),
        Key::K => letter_byte(b'k', shift),
        Key::L => letter_byte(b'l', shift),
        Key::M => letter_byte(b'm', shift),
        Key::N => letter_byte(b'n', shift),
        Key::O => letter_byte(b'o', shift),
        Key::P => letter_byte(b'p', shift),
        Key::Q => letter_byte(b'q', shift),
        Key::R => letter_byte(b'r', shift),
        Key::S => letter_byte(b's', shift),
        Key::T => letter_byte(b't', shift),
        Key::U => letter_byte(b'u', shift),
        Key::V => letter_byte(b'v', shift),
        Key::W => letter_byte(b'w', shift),
        Key::X => letter_byte(b'x', shift),
        Key::Y => letter_byte(b'y', shift),
        Key::Z => letter_byte(b'z', shift),
        Key::Num0 => b'0',
        Key::Num1 => b'1',
        Key::Num2 => b'2',
        Key::Num3 => b'3',
        Key::Num4 => b'4',
        Key::Num5 => b'5',
        Key::Num6 => b'6',
        Key::Num7 => b'7',
        Key::Num8 => b'8',
        Key::Num9 => b'9',
        Key::Colon => b':',
        Key::Comma => b',',
        Key::Backslash => b'\\',
        Key::Slash => b'/',
        Key::Pipe => b'|',
        Key::Questionmark => b'?',
        Key::Exclamationmark => b'!',
        Key::OpenBracket => b'[',
        Key::CloseBracket => b']',
        Key::OpenCurlyBracket => b'{',
        Key::CloseCurlyBracket => b'}',
        Key::Backtick => b'`',
        Key::Minus => b'-',
        Key::Period => b'.',
        Key::Plus => b'+',
        Key::Equals => b'=',
        Key::Semicolon => b';',
        Key::Quote => b'\'',
        _ => return None,
    };
    Some(byte)
}

fn letter_byte(lowercase: u8, shift: bool) -> u8 {
    if shift {
        lowercase.to_ascii_uppercase()
    } else {
        lowercase
    }
}

fn control_key_byte(key: Key, modifiers: Modifiers) -> Option<u8> {
    if !modifiers.ctrl || modifiers.mac_cmd {
        return None;
    }
    let offset = match key {
        Key::Space => 0,
        Key::A => 1,
        Key::B => 2,
        Key::C => 3,
        Key::D => 4,
        Key::E => 5,
        Key::F => 6,
        Key::G => 7,
        Key::H => 8,
        Key::I => 9,
        Key::J => 10,
        Key::K => 11,
        Key::L => 12,
        Key::M => 13,
        Key::N => 14,
        Key::O => 15,
        Key::P => 16,
        Key::Q => 17,
        Key::R => 18,
        Key::S => 19,
        Key::T => 20,
        Key::U => 21,
        Key::V => 22,
        Key::W => 23,
        Key::X => 24,
        Key::Y => 25,
        Key::Z => 26,
        Key::OpenBracket => 27,
        Key::Backslash | Key::Pipe => 28,
        Key::CloseBracket => 29,
        Key::Num6 => 30,
        Key::Minus => 31,
        _ => return None,
    };
    Some(offset)
}

fn enable_terminal_ime(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: egui::Rect,
    anchor_extra_cells: usize,
) {
    let cursor_rect =
        terminal_ime_cursor_rect(backend, rect, anchor_extra_cells).unwrap_or_else(|| {
            egui::Rect::from_min_size(rect.left_top(), Vec2::new(1.0, backend.size.cell_height))
        });
    ui.ctx().output_mut(|output| {
        output.ime = Some(egui::output::IMEOutput {
            purpose: egui::IMEPurpose::Terminal,
            rect: cursor_rect,
            cursor_rect,
            should_interrupt_composition: false,
        });
    });
}

/// Detects copy requests that should copy terminal selection text.
fn terminal_selection_copy_requested(ui: &Ui) -> bool {
    ui.input(|input| terminal_selection_copy_requested_from_events(&input.events, input.modifiers))
}

/// Detects terminal-selection copy without stealing Ctrl+C interrupts.
fn terminal_selection_copy_requested_from_events(
    events: &[Event],
    active_modifiers: Modifiers,
) -> bool {
    events.iter().any(|event| match event {
        egui::Event::Copy => terminal_selection_copy_modifiers(active_modifiers),
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => terminal_selection_copy_key_event(*key, *modifiers),
        _ => false,
    })
}

/// Detects platform copy events that should copy terminal selection.
fn terminal_selection_copy_modifiers(modifiers: Modifiers) -> bool {
    // 触发条件：Linux/Windows 上 Ctrl+C 可同时带 command alias。
    // 不能把它按平台 Copy 处理：终端里 Ctrl+C 的主语义是 ETX。
    // 防止回归：有选区时 Ctrl+C 只复制、不再中断子进程。
    if modifiers.alt {
        return false;
    }
    if modifiers.ctrl {
        return modifiers.shift && !modifiers.mac_cmd;
    }
    modifiers.mac_cmd || modifiers.command
}

/// Detects key copy chords that should copy terminal selection.
fn terminal_selection_copy_key_event(key: Key, modifiers: Modifiers) -> bool {
    terminal_copy_key_event(key, modifiers)
        || (key == Key::C
            && !modifiers.ctrl
            && !modifiers.alt
            && (modifiers.mac_cmd || modifiers.command))
}

/// Removes padding cells from the end of a copied terminal line.
fn trim_trailing_spaces(text: &mut String) {
    let trimmed_len = text.trim_end_matches(' ').len();
    text.truncate(trimmed_len);
}

/// 返回当前 terminal 光标对应的 IME 候选窗锚点。
fn terminal_ime_cursor_rect(
    backend: &TerminalBackend,
    terminal_rect: egui::Rect,
    anchor_extra_cells: usize,
) -> Option<Rect> {
    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let line = content.cursor.point.line.0 + display_offset;
    if line < 0 || line >= backend.size.lines as i32 {
        return None;
    }
    let mut line = line;
    let mut column = content
        .cursor
        .point
        .column
        .0
        .min(backend.size.cols as usize);
    if anchor_extra_cells > 0 {
        let cols = backend.size.cols.max(1) as usize;
        let shifted = column.saturating_add(anchor_extra_cells);
        line = (line + (shifted / cols) as i32).min(backend.size.lines as i32 - 1);
        column = shifted % cols;
    }
    let x = terminal_rect.left() + backend.size.cell_width * column as f32;
    let y = terminal_rect.top() + backend.size.cell_height * line as f32;
    Some(Rect::from_min_size(
        Pos2::new(x, y),
        Vec2::new(1.0, backend.size.cell_height.max(1.0)),
    ))
}

/// 根据 egui IME 事件推导 Agent terminal 当前帧组合态。
///
/// egui 0.37 不再转发 winit 的 Enabled/Disabled：非空 `Preedit` 表示正在组字，
/// 空 `Preedit` 表示输入法收起，`Commit` 是最终结果。
/// 需要跨事件保留“这一帧仍由 IME 接管按键”的语义。例：`Commit("你")` -> 2 cells。
fn terminal_ime_frame_state(
    events: &[egui::Event],
    previous_composing: bool,
) -> TerminalImeFrameState {
    let mut state = TerminalImeFrameState {
        composing_for_keys: previous_composing,
        composing_after: previous_composing,
        anchor_extra_cells: 0,
    };
    for event in events {
        match event {
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if text.is_empty() => {
                // 输入法收起（取消或提交前的清空）：本帧按键归属不变。
                state.composing_after = false;
            }
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                state.composing_for_keys = true;
                state.composing_after = true;
                if cfg!(windows) {
                    state.anchor_extra_cells = terminal_text_width(text);
                }
            }
            egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                state.composing_for_keys = true;
                state.composing_after = false;
                if cfg!(windows) && state.anchor_extra_cells == 0 {
                    state.anchor_extra_cells = terminal_text_width(text);
                }
            }
            _ => {}
        }
    }
    state
}

/// 返回文本在终端里的显示 cell 宽度。
///
/// 适用场景：Windows IME 候选锚点需要临时跟随中文宽字符。例：`你好` -> 4。
fn terminal_text_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn ime_commit_texts(events: &[egui::Event]) -> impl Iterator<Item = String> + '_ {
    events.iter().filter_map(|event| match event {
        egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    })
}

fn ime_commit_texts_without_text_duplicates(events: &[egui::Event]) -> Vec<String> {
    ime_commit_texts(events)
        .filter(|commit| {
            !events
                .iter()
                .any(|event| terminal_text_event_matches(event, commit))
        })
        .collect()
}

fn terminal_text_event_matches(event: &egui::Event, value: &str) -> bool {
    matches!(event, egui::Event::Text(text) if text == value)
}

/// 构建嵌入式 terminal surface 使用的 alacritty 配置。
fn terminal_config() -> term::Config {
    // 触发条件：直接使用 alacritty_terminal 时需要显式控制配置。
    // 不能用 default()：alacritty 默认保留 10k scrollback，内存成本过高。
    // 防止空闲 agent/terminal surface 长期持有大 grid history。
    term::Config {
        scrolling_history: TERMINAL_SCROLLBACK_HISTORY_LINES,
        // 触发条件：Helix/现代 TUI 通过 kitty keyboard protocol 请求
        // Super/Cmd、Ctrl+Shift 等传统 PTY 表达不了的组合键。
        // 不能只看 TermMode：alacritty 默认会忽略协议请求，mode 不会生效。
        // 防止回归：Cmd+[ 这类配置好的快捷键在嵌入 terminal 中无响应。
        kitty_keyboard: true,
        ..term::Config::default()
    }
}

/// 只把保存的 workspace terminal 文本快照恢复到模拟器。
fn restore_terminal_history(term: &Arc<FairMutex<Term<TerminalEventProxy>>>, history: &str) {
    if history.is_empty() {
        return;
    }
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    let mut term = term.lock();
    let restored = restored_terminal_history_bytes(history);
    parser.advance(&mut *term, restored.as_bytes());
    term.scroll_display(Scroll::Bottom);
}

/// 把保存的纯文本快照转换成终端回放可用的换行序列。
fn restored_terminal_history_bytes(history: &str) -> String {
    // 触发条件：从磁盘恢复 workspace terminal 的纯文本历史。
    // 不能直接写 \n：终端 LF 只下移，不会回到第 0 列。
    // 防止恢复后每一行继承上一行光标列，出现阶梯式错位。
    history
        .trim_end_matches('\n')
        .lines()
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n"
}

/// 把 workspace terminal 的 scrollback 和可见屏幕导出为纯文本。
fn terminal_history_snapshot(backend: &TerminalBackend) -> String {
    let term = backend.term.lock();
    let grid = term.grid();
    let mut lines = Vec::new();
    for line in grid.topmost_line().0..=grid.bottommost_line().0 {
        let mut text = String::new();
        for column in 0..grid.columns() {
            let cell = &grid[Line(line)][Column(column)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            text.push(cell.c);
        }
        trim_trailing_spaces(&mut text);
        lines.push(text);
    }
    while lines.first().is_some_and(String::is_empty) {
        lines.remove(0);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// Renders a borrowed alacritty terminal view directly into egui.
fn terminal_view(
    ui: &mut Ui,
    backend: &mut TerminalBackend,
    size: Vec2,
    mode: gui_theme::ThemeMode,
    font_id: FontId,
    request_focus: bool,
    accept_input: bool,
    workspace_root: &Path,
) -> egui::Response {
    let sense = if accept_input {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if request_focus {
        uiloop::egui::keep_focus(&response);
    } else {
        response.surrender_focus();
    }

    let font_measure = terminal_font_measure(ui, &font_id);
    backend.resize(size, font_measure);
    if accept_input {
        handle_terminal_pointer(ui, backend, rect, &response);
        update_terminal_mouse_cursor(ui, backend, &response);
    }
    paint_terminal(ui, backend, rect, mode, &font_id);
    if accept_input {
        paint_terminal_click_hover(ui, backend, rect, &response, workspace_root);
    }
    response
}

/// Updates the platform cursor according to terminal mouse reporting mode.
fn update_terminal_mouse_cursor(ui: &Ui, backend: &TerminalBackend, response: &egui::Response) {
    if !response.hovered() {
        return;
    }
    let mouse_mode = backend.term.lock().mode().intersects(TermMode::MOUSE_MODE);
    if mouse_mode {
        ui.ctx().set_cursor_icon(CursorIcon::Default);
    } else {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
}

/// Converts remaining bell flash duration to overlay alpha.
fn terminal_bell_flash_alpha(remaining: Duration) -> u8 {
    let total = TERMINAL_BELL_FLASH_DURATION.as_secs_f32();
    let fraction = (remaining.as_secs_f32() / total).clamp(0.0, 1.0);
    (48.0 * fraction).round() as u8
}

/// 终端字体测量结果，适用于 PTY 尺寸和绘制策略共用。
struct TerminalFontMeasure {
    /// 单个终端 cell 的 egui 尺寸。
    cell_size: Vec2,
    /// 当前 ASCII 字体是否可以安全合并成 text run。
    ascii_text_runs: bool,
}

/// 测量终端字体 cell，适用于 PTY resize 和 ASCII 绘制合并判断。
fn terminal_font_measure(ui: &Ui, font_id: &FontId) -> TerminalFontMeasure {
    let ascii_galley = ui.painter().layout_no_wrap(
        "0123456789abcdefghijklmnopqrstuvwxyz".to_string(),
        font_id.clone(),
        egui::Color32::WHITE,
    );
    let primary = ui.fonts_mut(|fonts| {
        let space_width = fonts.glyph_width(font_id, ' ');
        TerminalFontMetrics {
            ascii_sample_width: ascii_galley.rect.width(),
            ascii_sample_chars: 36,
            space_width,
            row_height: fonts.row_height(font_id),
            ascii_monospace: terminal_ascii_is_monospace(space_width, |ch| {
                fonts.glyph_width(font_id, ch)
            }),
        }
    });
    let cjk_galley = ui.painter().layout_no_wrap(
        "中文，了".to_string(),
        font_id.clone(),
        egui::Color32::WHITE,
    );
    terminal_cell_measure_from_metrics(
        primary,
        CjkTerminalFontMetrics {
            sample_width: cjk_galley.rect.width(),
            sample_chars: 4,
            sample_height: cjk_galley.rect.height(),
        },
    )
}

/// egui 字体库里读取到的主终端字体指标。
struct TerminalFontMetrics {
    /// 当前终端字体中混合 ASCII 样本的总宽度。
    ascii_sample_width: f32,
    /// 混合 ASCII 样本包含的字符数。
    ascii_sample_chars: usize,
    /// 终端空白格使用的空格字形宽度。
    space_width: f32,
    /// 主终端字体族上报的行高。
    row_height: f32,
    /// 所有可打印 ASCII 与空格是否同宽；只有真正等宽才能整段排版而不偏离 cell 网格。
    ascii_monospace: bool,
}

/// 判断字体的可打印 ASCII 是否与空格严格同宽。
///
/// 适用场景：决定终端能否把一行 ASCII 合并成一个 LayoutJob。示例：等宽字体 -> true，比例字体 -> false。
fn terminal_ascii_is_monospace(space_width: f32, mut glyph_width: impl FnMut(char) -> f32) -> bool {
    space_width > 0.0
        && (b'!'..=b'~').all(|byte| (glyph_width(char::from(byte)) - space_width).abs() <= 0.01)
}

/// 通过真实布局样本测得的 CJK fallback 指标。
struct CjkTerminalFontMetrics {
    /// CJK 样本布局后的总宽度。
    sample_width: f32,
    /// CJK 样本包含的字符数。
    sample_chars: usize,
    /// CJK 样本布局后的高度。
    sample_height: f32,
}

/// 组合主字体和 CJK fallback 指标，适用于终端 cell 测量。
fn terminal_cell_measure_from_metrics(
    primary: TerminalFontMetrics,
    cjk: CjkTerminalFontMetrics,
) -> TerminalFontMeasure {
    // 触发条件：Agent 终端同时启用 ASCII 等宽字体和中文 fallback 字体。
    // 不能用 CJK fallback 宽度抬高列宽：PTY 会收到偏小的列数，
    // 子进程的原始输出会按错误宽度重排并插入大量对齐空格。
    // 也不能用 W 这种极宽字母：彩色 token 分段绘制时会产生假空格。
    // 防止回归：中文仍可用较高行高显示，但 ASCII 列宽贴近真实单列。
    let _ = cjk.sample_width;
    let _ = cjk.sample_chars;
    // 等宽字体直接用真实字形宽度：样本 galley 的外框会做像素取整，平均值会略大于字宽，
    // 让整段排版的字形和 cell 网格逐列错开。
    let ascii_cell_width = if primary.ascii_monospace {
        primary.space_width
    } else {
        primary.ascii_sample_width / primary.ascii_sample_chars.max(1) as f32
    };
    let cell_width = ascii_cell_width.max(primary.space_width).max(1.0);
    TerminalFontMeasure {
        cell_size: Vec2::new(
            cell_width,
            primary.row_height.max(cjk.sample_height).ceil().max(1.0),
        ),
        // 触发条件：一行终端输出有上百个可见字符。
        // 合并时每个颜色是 LayoutJob 内独立 section，不会吃掉相邻 cell 的 ANSI 颜色。
        // 只有真正等宽时才合并：比例字体整段排版会让字形偏离 cell 网格。
        ascii_text_runs: primary.ascii_monospace,
    }
}

/// Handles pointer selection and scroll against the borrowed terminal backend.
fn handle_terminal_pointer(
    ui: &Ui,
    backend: &mut TerminalBackend,
    rect: Rect,
    response: &egui::Response,
) {
    let term_mode = *backend.term.lock().mode();
    // Trigger: pointer selection is implemented locally when the child app is
    // not responsible for selection.
    // Why not rely on drag_started: egui double/triple clicks are plain clicks,
    // so drag selection never runs and the terminal appears inert.
    // Prevents: semantic and line selection regressions for copied agent text.
    if response.triple_clicked_by(PointerButton::Primary) {
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
        {
            backend.start_selection_with_type(rect, pos, SelectionType::Lines);
        }
        return;
    }
    if response.double_clicked_by(PointerButton::Primary) {
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
        {
            backend.start_selection_with_type(rect, pos, SelectionType::Semantic);
        }
        return;
    }
    if term_mode.intersects(TermMode::MOUSE_MODE) {
        let bytes = ui.input(|state| {
            let input = TerminalPointerInput {
                modifiers: state.modifiers,
                pointer_pos: state.pointer.interact_pos(),
                primary_down: state.pointer.primary_down(),
                secondary_down: state.pointer.secondary_down(),
                middle_down: state.pointer.middle_down(),
            };
            terminal_mouse_input_bytes(&state.events, &input, rect, backend.size, term_mode)
        });
        if !bytes.is_empty() {
            backend.write_bytes(bytes);
        }
        return;
    }

    if response.drag_started()
        && let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
    {
        backend.start_selection(rect, pos);
    }
    if response.dragged()
        && let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
    {
        backend.update_selection(rect, pos);
    }
    if response.hovered()
        && ui
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| rect.contains(pos))
    {
        let scroll_y = ui.input(|input| input.smooth_scroll_delta.y);
        let lines = (scroll_y / backend.size.cell_height).round() as i32;
        backend.scroll(lines);
    }
}

/// Resolves a clicked Agent terminal URL or `path:line` token.
fn terminal_output_click(
    backend: &TerminalBackend,
    rect: Rect,
    response: &egui::Response,
    workspace_root: &Path,
    output_roots: &[PathBuf],
) -> Option<TerminalOutputClick> {
    if !response.clicked_by(PointerButton::Primary)
        || response.double_clicked()
        || response.triple_clicked()
    {
        return None;
    }
    let pos = response.interact_pointer_pos()?;
    if let Some(matched) = terminal_url_match_at_pos(backend, rect, pos) {
        return Some(TerminalOutputClick::Url(matched.url));
    }
    let matched = terminal_file_match_at_pos(backend, rect, pos, workspace_root)?;
    let path = resolve_terminal_file_path_from_roots(workspace_root, &matched.path, output_roots);
    terminal_output_click_for_resolved_path(path, matched.line, matched.end_line)
}

/// 将已解析的终端路径转成纯语法点击候选。
fn terminal_output_click_for_resolved_path(
    path: PathBuf,
    line: usize,
    end_line: Option<usize>,
) -> Option<TerminalOutputClick> {
    Some(TerminalOutputClick::PathCandidate(TerminalFileLineClick {
        path,
        line,
        end_line,
    }))
}

/// 在后台完成终端路径 metadata 分类。
pub(super) fn classify_terminal_output_path_click(
    click: TerminalFileLineClick,
) -> Option<TerminalOutputClick> {
    let path = click.path.clone();
    if path.is_dir() || (path.is_file() && is_terminal_image_path(&path)) {
        return Some(TerminalOutputClick::RevealPath(path));
    }
    path.is_file()
        .then_some(TerminalOutputClick::FileLine(click))
}

/// 在后台按 Agent、Helix、workspace 根目录解析并分类 TUI 路径点击。
///
/// 适用场景：TUI 点击相对路径。示例：`src/main.rs:12` -> 绝对文件目标。
pub(super) fn classify_tui_terminal_output_path_click(
    mut click: TerminalFileLineClick,
    workspace: TerminalWorkspaceMetadata,
) -> Option<TerminalOutputClick> {
    let roots = terminal_output_search_roots(&workspace);
    click.path = resolve_terminal_file_path_from_roots(&workspace.path, &click.path, &roots);
    classify_terminal_output_path_click(click)
}

/// Paints an underline over hovered clickable Agent output.
fn paint_terminal_click_hover(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: Rect,
    response: &egui::Response,
    workspace_root: &Path,
) {
    if !response.hovered() {
        return;
    }
    let Some(pos) = ui.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    if let Some(matched) = terminal_url_match_at_pos(backend, rect, pos) {
        paint_terminal_match_underline(
            ui,
            backend,
            rect,
            matched.visible_line,
            matched.start_column,
            matched.end_column,
        );
        return;
    }
    let Some(matched) = terminal_file_match_at_pos(backend, rect, pos, workspace_root) else {
        return;
    };
    paint_terminal_match_underline(
        ui,
        backend,
        rect,
        matched.visible_line,
        matched.start_column,
        matched.end_column,
    );
}

/// Paints the underline for one clickable terminal token.
fn paint_terminal_match_underline(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: Rect,
    visible_line: i32,
    start_column: usize,
    end_column: usize,
) {
    let y = rect.top() + backend.size.cell_height * (visible_line as f32 + 1.0) - 2.0;
    let x1 = rect.left() + backend.size.cell_width * start_column as f32;
    let x2 = rect.left() + backend.size.cell_width * end_column as f32;
    ui.painter_at(rect).line_segment(
        [Pos2::new(x1, y), Pos2::new(x2, y)],
        Stroke::new(1.0, gui_theme::primary()),
    );
}

/// Resolves a terminal position to an http/https URL token match.
fn terminal_url_match_at_pos(
    backend: &TerminalBackend,
    rect: Rect,
    pos: Pos2,
) -> Option<TerminalUrlMatch> {
    if !rect.contains(pos) {
        return None;
    }
    let column = ((pos.x - rect.left()) / backend.size.cell_width).floor() as usize;
    let visible_line = ((pos.y - rect.top()) / backend.size.cell_height).floor() as i32;
    if visible_line < 0 {
        return None;
    }
    let line = terminal_visible_line_text(backend, visible_line)?;
    url_match_at_column(&line, column, visible_line)
}

/// Reads one visible terminal line as plain text.
fn terminal_visible_line_text(backend: &TerminalBackend, visible_line: i32) -> Option<String> {
    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let mut cells = vec![' '; backend.size.cols as usize];
    let mut seen = false;
    for indexed in content.display_iter {
        let line = indexed.point.line.0 + display_offset;
        if line != visible_line {
            continue;
        }
        let cell = indexed.cell;
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let column = indexed.point.column.0;
        if let Some(slot) = cells.get_mut(column) {
            *slot = cell.c;
            seen = true;
        }
    }
    if !seen {
        return None;
    }
    let mut text = cells.into_iter().collect::<String>();
    trim_trailing_spaces(&mut text);
    Some(text)
}

/// 一行可见 terminal 文本及对应 cell 样式。
#[derive(Debug, Clone)]
struct TerminalVisibleLine {
    /// 去掉右侧空白后的可见文本。
    text: String,
    /// 和 `text` 按 terminal column 对齐的字符。
    chars: Vec<char>,
    /// 和 `text` 按 terminal column 对齐的样式标记。
    flags: Vec<Flags>,
}

/// Reads visible terminal lines and cursor line for lightweight composer scraping.
fn terminal_visible_text_snapshot(
    backend: &TerminalBackend,
) -> (Vec<TerminalVisibleLine>, Option<usize>) {
    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let line_count = backend.size.lines as usize;
    let col_count = backend.size.cols as usize;
    let mut cells = vec![vec![' '; col_count]; line_count];
    let mut flags = vec![vec![Flags::empty(); col_count]; line_count];
    let mut seen = vec![false; line_count];
    for indexed in content.display_iter {
        let visible_line = indexed.point.line.0 + display_offset;
        if visible_line < 0 || visible_line >= backend.size.lines as i32 {
            continue;
        }
        let cell = indexed.cell;
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let line = visible_line as usize;
        let column = indexed.point.column.0;
        if let Some(slot) = cells
            .get_mut(line)
            .and_then(|line_cells| line_cells.get_mut(column))
        {
            *slot = cell.c;
            if let Some(flag_slot) = flags
                .get_mut(line)
                .and_then(|line_flags| line_flags.get_mut(column))
            {
                *flag_slot = cell.flags;
            }
            seen[line] = true;
        }
    }
    let lines = cells
        .into_iter()
        .zip(flags)
        .zip(seen)
        .map(|((mut line_cells, mut line_flags), line_seen)| {
            if !line_seen {
                TerminalVisibleLine {
                    text: String::new(),
                    chars: Vec::new(),
                    flags: Vec::new(),
                }
            } else {
                while line_cells.last().is_some_and(|ch| *ch == ' ') {
                    line_cells.pop();
                    line_flags.pop();
                }
                let text = line_cells.iter().collect::<String>();
                TerminalVisibleLine {
                    text,
                    chars: line_cells,
                    flags: line_flags,
                }
            }
        })
        .collect::<Vec<_>>();
    let cursor_line = content.cursor.point.line.0 + display_offset;
    let cursor_line = (cursor_line >= 0 && cursor_line < backend.size.lines as i32)
        .then_some(cursor_line as usize);
    (lines, cursor_line)
}

/// Extracts the active Agent composer draft from the terminal screen buffer.
fn terminal_agent_input_text_snapshot(backend: &TerminalBackend) -> Option<String> {
    let (lines, cursor_line) = terminal_visible_text_snapshot(backend);
    let cursor_line = cursor_line?;
    let prompt_line = terminal_find_agent_prompt_line(&lines, cursor_line)?;
    if terminal_prompt_belongs_to_transient_view(&lines, prompt_line) {
        return None;
    }
    let mut segments = Vec::new();
    let mut all_segments_dim = true;
    for line in lines.iter().skip(prompt_line).take(64) {
        if terminal_composer_stop_line(line, segments.is_empty()) {
            break;
        }
        if let Some((segment, segment_is_dim)) =
            terminal_composer_line_text(line, segments.is_empty())
        {
            if !segment.trim().is_empty() && !segment_is_dim {
                all_segments_dim = false;
            }
            segments.push(segment);
        }
    }
    let mut text = segments.join("\n");
    trim_trailing_blank_lines(&mut text);
    let trimmed = text.trim();
    if trimmed.is_empty() || all_segments_dim {
        None
    } else {
        Some(text)
    }
}

/// 检查 Codex 光标是否位于真实 composer，而不是启动页或临时弹窗。
///
/// Example: update dialog with `›` -> false; empty composer with `›` -> true.
fn terminal_agent_composer_ready(backend: &TerminalBackend) -> bool {
    let (lines, cursor_line) = terminal_visible_text_snapshot(backend);
    let Some(cursor_line) = cursor_line else {
        return false;
    };
    let Some(prompt_line) = terminal_find_agent_prompt_line(&lines, cursor_line) else {
        return false;
    };
    !terminal_prompt_belongs_to_transient_view(&lines, prompt_line)
}

/// 导出 remote WebSocket 使用的完整 terminal buffer 快照。
fn terminal_remote_snapshot(source: &TerminalRemoteOutputSource) -> TerminalRemoteSnapshot {
    let term = source.term.lock();
    let mode = source
        .theme_mode
        .lock()
        .map(|mode| *mode)
        .unwrap_or(gui_theme::ThemeMode::Dark);
    let content = term.renderable_content();
    let grid = term.grid();
    let cols = grid.columns();
    let mut rows = Vec::with_capacity(grid.total_lines());
    let mut current_line = None;
    let mut current_runs = Vec::new();
    let mut current_style = None;
    let mut current_wrapped = false;
    // 触发条件：Remote Web 端订阅具体 Agent terminal 输出。
    // 不能导出完整 scrollback：每行每 cell 都要序列化并进入浏览器。
    // 防止回归：Web 连接因大 JSON 和海量 DOM 占满 CPU。
    let top_line = grid.topmost_line();
    let bottom_line = grid.bottommost_line();
    let export_top = Line(
        bottom_line
            .0
            .saturating_sub(TERMINAL_REMOTE_EXPORT_LINES.saturating_sub(1))
            .max(top_line.0),
    );
    // iter_from 会先前进再返回 cell；从上一行末尾开始才包含首行。
    let start = Point::new(Line(export_top.0.saturating_sub(1)), grid.last_column());

    for indexed in grid.iter_from(start) {
        let line = indexed.point.line.0;
        if current_line.is_some_and(|current| current != line) {
            rows.push(TerminalRemoteRow {
                line_index: current_line.unwrap_or(line),
                wrapped: current_wrapped,
                runs: std::mem::take(&mut current_runs),
            });
            current_wrapped = false;
            current_style = None;
        }
        current_line = Some(line);
        let cell = indexed.cell;
        current_wrapped |= cell.flags.contains(Flags::WRAPLINE);
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        terminal_remote_push_cell(
            &mut current_runs,
            &mut current_style,
            cell,
            content.colors,
            mode,
        );
    }

    if let Some(line_index) = current_line {
        rows.push(TerminalRemoteRow {
            line_index,
            wrapped: current_wrapped,
            runs: current_runs,
        });
    }

    TerminalRemoteSnapshot {
        cols,
        screen_rows: grid.screen_lines(),
        rows,
        cursor: TerminalRemoteCursor {
            line_index: content.cursor.point.line.0,
            col_index: content.cursor.point.column.0,
            shape: terminal_remote_cursor_shape(content.cursor.shape),
        },
        palette: terminal_remote_palette(mode),
        terminal_scroll: termframe::term::owns_scroll(&term),
    }
}

/// 返回本机字符界面生成 ANSI 时使用的主题。
///
/// 适用场景：theme mutex 被 poisoned 时回退。示例：lock error -> dark。
fn terminal_tui_theme_mode(theme_mode: &Arc<Mutex<gui_theme::ThemeMode>>) -> gui_theme::ThemeMode {
    theme_mode
        .lock()
        .map(|mode| *mode)
        .unwrap_or(gui_theme::ThemeMode::Dark)
}

/// 把 cell 追加到当前行，相邻同样式内容只复用已有 run。
///
/// 适用场景：terminal 快照热路径。示例：连续默认色文本 -> 单个 run、两次 RGB 格式化。
fn terminal_remote_push_cell(
    runs: &mut Vec<TerminalRemoteRun>,
    current_style: &mut Option<TerminalRemoteRunStyle>,
    cell: &Cell,
    colors: &alacritty_terminal::term::color::Colors,
    mode: gui_theme::ThemeMode,
) {
    let style = terminal_remote_run_style(cell, colors, mode);
    if current_style.as_ref() == Some(&style)
        && let Some(last) = runs.last_mut()
    {
        terminal_remote_append_cell_text(&mut last.text, cell);
        return;
    }
    let mut text = String::new();
    terminal_remote_append_cell_text(&mut text, cell);
    runs.push(TerminalRemoteRun {
        text,
        fg: terminal_remote_color(style.fg),
        bg: terminal_remote_color(style.bg),
        bold: style.bold,
        italic: style.italic,
        dim: style.dim,
        hidden: style.hidden,
        inverse: style.inverse,
        underline: style.underline,
        strikeout: style.strikeout,
    });
    *current_style = Some(style);
}

/// 构造不分配字符串的 remote run 样式键。
///
/// 适用场景：高频快照中的相邻 cell 比较。示例：ANSI red -> 已解析红色键。
fn terminal_remote_run_style(
    cell: &Cell,
    colors: &alacritty_terminal::term::color::Colors,
    mode: gui_theme::ThemeMode,
) -> TerminalRemoteRunStyle {
    let (fg, bg) = terminal_cell_colors(cell, false, colors, mode);
    TerminalRemoteRunStyle {
        fg,
        bg,
        bold: cell.flags.intersects(Flags::BOLD | Flags::DIM_BOLD),
        italic: cell.flags.contains(Flags::ITALIC),
        dim: cell.flags.intersects(Flags::DIM | Flags::DIM_BOLD),
        hidden: cell.flags.contains(Flags::HIDDEN),
        inverse: cell.flags.contains(Flags::INVERSE),
        underline: terminal_remote_underline(cell.flags),
        strikeout: cell.flags.contains(Flags::STRIKEOUT),
    }
}

/// 把一个 cell 的可见字符和组合字符追加到 run 文本。
///
/// 适用场景：新建或复用 remote run。示例：隐藏字符 -> 空格。
fn terminal_remote_append_cell_text(text: &mut String, cell: &Cell) {
    if cell.flags.contains(Flags::HIDDEN) {
        text.push(' ');
    } else {
        text.push(cell.c);
    }
    for mark in cell.zerowidth().unwrap_or_default() {
        text.push(*mark);
    }
}

/// 把 egui 颜色序列化成 remote API 约定的 RGB 字符串。
fn terminal_remote_color(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// 构造 remote Web 可直接使用的 terminal 调色板。
///
/// Example: `Dark` -> palette uses the same default colors as OSC 10/11/12.
fn terminal_remote_palette(mode: gui_theme::ThemeMode) -> TerminalRemotePalette {
    TerminalRemotePalette {
        foreground: terminal_remote_color(gui_theme::terminal_text_for(mode)),
        background: terminal_remote_color(gui_theme::bg_for(mode)),
        cursor: terminal_remote_color(gui_theme::terminal_text_for(mode)),
        muted: terminal_remote_color(gui_theme::muted_for(mode)),
        primary: terminal_remote_color(gui_theme::primary_for(mode)),
    }
}

/// 返回 remote API 使用的下划线名称。
fn terminal_remote_underline(flags: Flags) -> &'static str {
    if flags.contains(Flags::DOUBLE_UNDERLINE) {
        "double"
    } else if flags.contains(Flags::UNDERCURL) {
        "curly"
    } else if flags.contains(Flags::DOTTED_UNDERLINE) {
        "dotted"
    } else if flags.contains(Flags::DASHED_UNDERLINE) {
        "dashed"
    } else if flags.contains(Flags::UNDERLINE) {
        "single"
    } else {
        "none"
    }
}

/// 返回 remote API 使用的光标形状名称。
fn terminal_remote_cursor_shape(shape: CursorShape) -> &'static str {
    match shape {
        CursorShape::Block => "block",
        CursorShape::HollowBlock => "hollow_block",
        CursorShape::Underline => "underline",
        CursorShape::Beam => "beam",
        CursorShape::Hidden => "hidden",
    }
}

/// 为 append-only 比较构造不含逻辑行号的行签名。
fn terminal_remote_row_signatures(rows: &[TerminalRemoteRow]) -> Vec<TerminalRemoteRowSignature> {
    rows.iter()
        .map(|row| TerminalRemoteRowSignature {
            wrapped: row.wrapped,
            runs: row.runs.clone(),
        })
        .collect()
}

/// 找到当前 buffer 中从哪一行开始属于新增 append。
fn terminal_remote_append_start(
    previous: &[TerminalRemoteRowSignature],
    current: &[TerminalRemoteRowSignature],
) -> Option<usize> {
    if current.starts_with(previous) {
        return Some(previous.len());
    }
    let max_overlap = previous.len().min(current.len());
    for overlap in (1..=max_overlap).rev() {
        let previous_start = previous.len() - overlap;
        if previous[previous_start..] == current[..overlap] {
            return Some(overlap);
        }
    }
    // 触发条件：原地改写、清屏、全屏 TUI 重绘会破坏 append 前缀。
    // 不能发 patch：remote 协议明确只做 append-only。
    // 防止回归：Web 端把 spinner 或重绘误当成新增 transcript。
    None
}

/// Split result for text with Codex image placeholders.
struct ImagePlaceholderSegments {
    /// Plain text pieces around image placeholders.
    texts: Vec<String>,
    /// Placeholder labels in encounter order.
    placeholders: Vec<String>,
}

/// Splits text into plain segments and `[Image #N]` placeholders.
fn image_placeholder_segments(text: &str) -> Option<ImagePlaceholderSegments> {
    let mut texts = Vec::new();
    let mut placeholders = Vec::new();
    let mut cursor = 0;
    while cursor < text.len() {
        let Some(relative_start) = text[cursor..].find("[Image #") else {
            texts.push(text[cursor..].to_string());
            return Some(ImagePlaceholderSegments {
                texts,
                placeholders,
            });
        };
        let start = cursor + relative_start;
        texts.push(text[cursor..start].to_string());
        let after_prefix = start + "[Image #".len();
        let end = image_placeholder_end(text, after_prefix)?;
        placeholders.push(text[start..end].to_string());
        cursor = end;
    }
    texts.push(String::new());
    Some(ImagePlaceholderSegments {
        texts,
        placeholders,
    })
}

/// Builds terminal edit bytes that keep placeholders and rewrite surrounding text.
fn rewrite_text_preserving_placeholders_bytes(source: &[String], target: &[String]) -> Vec<u8> {
    if source.len() != target.len() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    // Ctrl+E moves to current line end; repeated at EOL advances to next line.
    push_repeated(&mut bytes, b"\x05", text_line_count(source) + 1);
    for index in (0..source.len()).rev() {
        // 触发条件：Codex composer 里有 `[Image #N]` 原子 element。
        // 不能用 Backspace 贴着 element 删除：源码里 delete_backward 会把
        // prev_atomic_boundary 落到 element start，replace_range 随后扩展并删图。
        // 防止回归：Cmd/Alt+N 应用翻译时把真实图片 attachment 变成普通文本或删掉。
        push_repeated(&mut bytes, b"\x1b[D", source[index].chars().count());
        push_repeated(&mut bytes, b"\x1b[3~", source[index].chars().count());
        bytes.extend(bracketed_paste_bytes(&target[index]));
        if index > 0 {
            if !text_segments_need_rewrite_before(source, target, index) {
                break;
            }
            push_repeated(&mut bytes, b"\x1b[D", target[index].chars().count());
            bytes.extend_from_slice(b"\x1b[D");
        }
    }
    push_repeated(&mut bytes, b"\x05", text_line_count(target) + 1);
    bytes
}

/// Returns whether any earlier text segment still needs cursor movement/editing.
fn text_segments_need_rewrite_before(source: &[String], target: &[String], end: usize) -> bool {
    source[..end]
        .iter()
        .chain(target[..end].iter())
        .any(|segment| !segment.is_empty())
}

/// Counts logical lines across all non-placeholder text segments.
fn text_line_count(texts: &[String]) -> usize {
    texts
        .iter()
        .map(|text| text.chars().filter(|ch| *ch == '\n').count())
        .sum::<usize>()
        + 1
}

/// Appends `seq` to `bytes` `count` times.
fn push_repeated(bytes: &mut Vec<u8>, seq: &[u8], count: usize) {
    for _ in 0..count {
        bytes.extend_from_slice(seq);
    }
}

/// Returns bracketed paste bytes so Codex receives text as literal input.
fn bracketed_paste_bytes(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() + 12);
    bytes.extend_from_slice(b"\x1b[200~");
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~");
    bytes
}

/// Returns the end byte index for `[Image #N]` starting after `#`.
fn image_placeholder_end(text: &str, after_prefix: usize) -> Option<usize> {
    let mut saw_digit = false;
    for (offset, ch) in text[after_prefix..].char_indices() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            continue;
        }
        return (saw_digit && ch == ']').then_some(after_prefix + offset + ch.len_utf8());
    }
    None
}

/// Detects Agent composer submit bytes sent through normal or kitty keyboard mode.
pub(super) fn terminal_agent_input_submit_bytes(bytes: &[u8]) -> bool {
    bytes.contains(&b'\r')
        || bytes
            .windows(b"\x1b[13u".len())
            .any(|part| part == b"\x1b[13u")
}

/// Finds the Codex prompt row nearest to the active cursor line.
fn terminal_find_agent_prompt_line(
    lines: &[TerminalVisibleLine],
    cursor_line: usize,
) -> Option<usize> {
    let lower_bound = cursor_line.saturating_sub(32);
    (lower_bound..=cursor_line).rev().find(|index| {
        lines
            .get(*index)
            .is_some_and(terminal_line_has_agent_prompt)
    })
}

/// Detects the first visible composer line rendered by Codex.
fn terminal_line_has_agent_prompt(line: &TerminalVisibleLine) -> bool {
    let Some((leading_spaces, prompt)) = terminal_prompt_column(line) else {
        return false;
    };
    leading_spaces <= 3 && (prompt == '›' || prompt == '!')
}

/// Returns whether the prompt belongs to a non-composer Codex transient view.
fn terminal_prompt_belongs_to_transient_view(
    lines: &[TerminalVisibleLine],
    prompt_line: usize,
) -> bool {
    let before_start = prompt_line.saturating_sub(8);
    lines[before_start..=prompt_line]
        .iter()
        .any(terminal_line_is_codex_transient_view_marker)
        || lines
            .iter()
            .skip(prompt_line.saturating_add(1))
            .take(8)
            .any(terminal_line_is_codex_transient_view_marker)
}

/// Detects Codex modal/list views that also render a selected row with `›`.
fn terminal_line_is_codex_transient_view_marker(line: &TerminalVisibleLine) -> bool {
    let text = line.text.trim();
    text == "Press enter to continue"
        || text.contains("Update available!")
        || text.contains("Skip until next version")
        || text.contains("Update now")
}

/// Returns whether the line should end composer text collection.
fn terminal_composer_stop_line(line: &TerminalVisibleLine, first_line: bool) -> bool {
    if first_line {
        return false;
    }
    line.text.trim().is_empty()
}

/// Strips Codex composer chrome from one visible input line.
fn terminal_composer_line_text(
    line: &TerminalVisibleLine,
    first_line: bool,
) -> Option<(String, bool)> {
    if line.text.is_empty() {
        return None;
    }
    let (text_start, text) = if first_line {
        terminal_strip_composer_prompt(line)?
    } else {
        let text_start = if line.chars.starts_with(&[' ', ' ']) {
            2
        } else {
            0
        };
        (text_start, line.chars[text_start..].iter().collect())
    };
    Some((text, terminal_line_text_is_dim(line, text_start)))
}

/// Returns the visible Agent composer line rect for popup anchoring.
fn terminal_agent_input_rect(backend: &TerminalBackend, terminal_rect: Rect) -> Option<Rect> {
    let (lines, cursor_line) = terminal_visible_text_snapshot(backend);
    let cursor_line = cursor_line?;
    let prompt_line = terminal_find_agent_prompt_line(&lines, cursor_line)?;
    if terminal_prompt_belongs_to_transient_view(&lines, prompt_line) {
        return None;
    }
    let top = terminal_rect.top() + backend.size.cell_height * prompt_line as f32;
    Some(Rect::from_min_size(
        egui::pos2(terminal_rect.left(), top),
        Vec2::new(terminal_rect.width(), backend.size.cell_height),
    ))
}

/// Returns the visible Codex composer prompt column and glyph.
fn terminal_prompt_column(line: &TerminalVisibleLine) -> Option<(usize, char)> {
    line.chars
        .iter()
        .enumerate()
        .find(|(_, ch)| !ch.is_whitespace())
        .map(|(column, ch)| (column, *ch))
}

/// Removes the live composer prefix used by Codex and shell mode prompts.
fn terminal_strip_composer_prompt(line: &TerminalVisibleLine) -> Option<(usize, String)> {
    let (prompt_column, prompt) = terminal_prompt_column(line)?;
    if prompt != '›' && prompt != '!' {
        return None;
    }
    let mut text_start = prompt_column + 1;
    while line
        .chars
        .get(text_start)
        .is_some_and(|ch| ch.is_whitespace())
    {
        text_start += 1;
    }
    let text = line.chars[text_start..].iter().collect();
    // 触发条件：Codex TUI 的 composer 只把 `›`/`!` 画在首行。
    // 不能直接复制整行：那会把 UI prompt 当作用户要翻译的内容。
    // 防止回归：快捷翻译结果混入终端 chrome 或空输入 placeholder。
    Some((text_start, text))
}

/// Detects Ratatui dimmed placeholder text rendered by Codex.
fn terminal_line_text_is_dim(line: &TerminalVisibleLine, text_start: usize) -> bool {
    let mut saw_text = false;
    for column in text_start..line.chars.len() {
        let Some(ch) = line.chars.get(column) else {
            continue;
        };
        if ch.is_whitespace() {
            continue;
        }
        saw_text = true;
        if !line
            .flags
            .get(column)
            .is_some_and(|flags| flags.intersects(Flags::DIM | Flags::DIM_BOLD))
        {
            return false;
        }
    }
    saw_text
}

/// Removes trailing blank lines while preserving intentional interior newlines.
fn trim_trailing_blank_lines(text: &mut String) {
    while text.ends_with('\n') || text.ends_with(' ') || text.ends_with('\t') {
        let Some(ch) = text.pop() else {
            break;
        };
        if ch == '\n' && !text.ends_with('\n') {
            break;
        }
    }
}

/// Finds an http/https URL token and returns its span.
fn url_match_at_column(line: &str, column: usize, visible_line: i32) -> Option<TerminalUrlMatch> {
    let mut search_start = 0usize;
    while search_start < line.len() {
        let http = line[search_start..].find("http://");
        let https = line[search_start..].find("https://");
        let relative_start = match (http, https) {
            (Some(http), Some(https)) => http.min(https),
            (Some(http), None) => http,
            (None, Some(https)) => https,
            (None, None) => return None,
        };
        let raw_start = search_start + relative_start;
        let raw_end = raw_start
            + line[raw_start..]
                .find(char::is_whitespace)
                .unwrap_or(line.len() - raw_start);
        let token = line[raw_start..raw_end].trim_end_matches(url_trim_char);
        let token_end = raw_start + token.len();
        let start_column = byte_to_terminal_column(line, raw_start);
        let end_column = byte_to_terminal_column(line, token_end);
        if !token.is_empty() && (start_column..end_column).contains(&column) {
            return Some(TerminalUrlMatch {
                url: token.to_string(),
                start_column,
                end_column,
                visible_line,
            });
        }
        search_start = raw_end.saturating_add(1);
    }
    None
}

/// Finds a `path:line` token that contains or sits near the clicked terminal column.
fn file_line_token_at_column(line: &str, column: usize) -> Option<TerminalFileLineClick> {
    file_line_match_at_column(line, column, 0).map(|matched| TerminalFileLineClick {
        path: matched.path,
        line: matched.line,
        end_line: matched.end_line,
    })
}

/// Finds a `path:line` or `path:start-end` token and returns its span.
fn file_line_match_at_column(
    line: &str,
    column: usize,
    visible_line: i32,
) -> Option<TerminalFileLineMatch> {
    let mut index = 0usize;
    while let Some((raw_start, raw_end)) = next_file_path_token_span(line, index) {
        index = raw_end;
        if index >= line.len() || !line[index..].starts_with(':') {
            index = next_char_index(line, index);
            continue;
        }
        let line_start = index + 1;
        let mut line_end = line_start;
        let bytes = line.as_bytes();
        while line_end < bytes.len() && bytes[line_end].is_ascii_digit() {
            line_end += 1;
        }
        if line_start == line_end {
            index = line_end;
            continue;
        }
        let mut token_end = line_end;
        let mut end_line = None;
        if token_end < bytes.len() && bytes[token_end] == b'-' {
            let range_start = token_end + 1;
            let mut range_end = range_start;
            while range_end < bytes.len() && bytes[range_end].is_ascii_digit() {
                range_end += 1;
            }
            if range_start < range_end {
                end_line = line[range_start..range_end]
                    .parse::<usize>()
                    .ok()
                    .map(|line| line.max(1));
                token_end = range_end;
            }
        }
        let path = line[raw_start..raw_end].trim_matches(file_line_trim_char);
        let trim_left = line[raw_start..raw_end].len().saturating_sub(path.len());
        let start = raw_start + trim_left;
        let start_column = byte_to_terminal_column(line, start);
        let end_column = byte_to_terminal_column(line, token_end);
        if !file_line_click_hits_token(start_column, end_column, column) {
            index = token_end;
            continue;
        }
        if path.is_empty() {
            index = token_end;
            continue;
        }
        let line_no = line[line_start..line_end].parse::<usize>().ok()?.max(1);
        return Some(TerminalFileLineMatch {
            path: PathBuf::from(path),
            line: line_no,
            end_line,
            start_column,
            end_column,
            visible_line,
        });
    }
    None
}

/// Resolves a terminal position to either `path:line` or a bare file path.
fn terminal_file_match_at_pos(
    backend: &TerminalBackend,
    rect: Rect,
    pos: Pos2,
    workspace_root: &Path,
) -> Option<TerminalFileLineMatch> {
    if !rect.contains(pos) {
        return None;
    }
    let column = ((pos.x - rect.left()) / backend.size.cell_width).floor() as usize;
    let visible_line = ((pos.y - rect.top()) / backend.size.cell_height).floor() as i32;
    if visible_line < 0 {
        return None;
    }
    let line = terminal_visible_line_text(backend, visible_line)?;
    let _ = workspace_root;
    terminal_output_match_at_column(&line, column, visible_line)
}

/// 从一行 terminal 纯文本中识别文件行或裸路径。
///
/// 适用场景：egui 与 TUI 共用相同语法。示例：点击 `./README.md` -> 路径匹配。
fn terminal_output_match_at_column(
    line: &str,
    column: usize,
    visible_line: i32,
) -> Option<TerminalFileLineMatch> {
    file_line_match_at_column(line, column, visible_line)
        .or_else(|| file_path_match_at_column(line, column, visible_line))
}

/// Finds a bare file or directory path token and returns it as a line-one target.
fn file_path_match_at_column(
    line: &str,
    column: usize,
    visible_line: i32,
) -> Option<TerminalFileLineMatch> {
    let mut index = 0usize;
    while let Some((raw_start, raw_end)) = next_file_path_token_span(line, index) {
        index = raw_end;
        let raw_token = &line[raw_start..raw_end];
        let path = raw_token.trim_matches(file_line_trim_char);
        let trim_left = raw_token.len().saturating_sub(path.len());
        let start = raw_start + trim_left;
        let end = start + path.len();
        let start_column = byte_to_terminal_column(line, start);
        let end_column = byte_to_terminal_column(line, end);
        if !file_line_click_hits_token(start_column, end_column, column) {
            continue;
        }
        if !path_may_be_file_reference(path) {
            continue;
        }
        let path_buf = PathBuf::from(path);
        return Some(TerminalFileLineMatch {
            path: path_buf,
            line: 1,
            end_line: None,
            start_column,
            end_column,
            visible_line,
        });
    }
    None
}

/// Allows clicks on list markers or tiny whitespace immediately before a token.
fn file_line_click_hits_token(start: usize, end: usize, column: usize) -> bool {
    let forgiving_start = start.saturating_sub(2);
    (forgiving_start..end).contains(&column)
}

/// Converts a UTF-8 byte index into the terminal column represented by chars.
fn byte_to_terminal_column(line: &str, byte_index: usize) -> usize {
    line[..byte_index.min(line.len())].chars().count()
}

/// Filters bare tokens so ordinary words do not become file candidates.
fn path_may_be_file_reference(path: &str) -> bool {
    path.contains('/') || path.starts_with('.') || path.starts_with('~')
}

/// Finds the next terminal path-like token span on UTF-8 character boundaries.
fn next_file_path_token_span(line: &str, mut index: usize) -> Option<(usize, usize)> {
    while index < line.len() {
        let ch = line[index..].chars().next()?;
        if file_line_path_char(ch) {
            break;
        }
        index += ch.len_utf8();
    }
    let start = index;
    while index < line.len() {
        let ch = line[index..].chars().next()?;
        if !file_line_path_char(ch) {
            break;
        }
        index += ch.len_utf8();
    }
    (start < index).then_some((start, index))
}

/// Advances one UTF-8 char from a known boundary.
fn next_char_index(line: &str, index: usize) -> usize {
    line.get(index..)
        .and_then(|rest| rest.chars().next())
        .map(|ch| index + ch.len_utf8())
        .unwrap_or(line.len())
}

/// 判断终端路径是否是图片，图片点击交给文件管理器定位。
fn is_terminal_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "png"
                    | "jpg"
                    | "jpeg"
                    | "gif"
                    | "webp"
                    | "bmp"
                    | "ico"
                    | "tif"
                    | "tiff"
                    | "heic"
                    | "heif"
                    | "avif"
                    | "svg"
            )
        })
        .unwrap_or(false)
}

/// Resolves a terminal output path against its terminal workspace root.
fn resolve_terminal_file_path(workspace_root: &Path, path: &Path) -> PathBuf {
    if let Some(expanded) = expand_terminal_home_path(path) {
        return expanded;
    }
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace_root.join(path)
    }
}

/// Resolves an Agent output path using Agent, Helix, then workspace roots.
fn resolve_terminal_file_path_from_roots(
    workspace_root: &Path,
    path: &Path,
    output_roots: &[PathBuf],
) -> PathBuf {
    if expand_terminal_home_path(path).is_some() || path.is_absolute() {
        return resolve_terminal_file_path(workspace_root, path);
    }
    let mut first_candidate = None;
    for root in output_roots
        .iter()
        .chain(std::iter::once(&workspace_root.to_path_buf()))
    {
        let candidate = root.join(path);
        first_candidate.get_or_insert_with(|| candidate.clone());
        if candidate.is_file() || candidate.is_dir() {
            return candidate;
        }
    }
    first_candidate.unwrap_or_else(|| workspace_root.join(path))
}

/// Builds ordered roots used for resolving relative Agent output paths.
fn terminal_output_search_roots(workspace: &TerminalWorkspaceMetadata) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for root in [
        workspace.agent_work_dir.as_ref(),
        workspace.helix_work_dir.as_ref(),
        Some(&workspace.path),
    ]
    .into_iter()
    .flatten()
    {
        if !roots.iter().any(|current| current == root) {
            roots.push(root.clone());
        }
    }
    roots
}

/// Expands shell-style home paths emitted by terminal output.
fn expand_terminal_home_path(path: &Path) -> Option<PathBuf> {
    let value = path.to_str()?;
    let home = crate::home::home_dir()?;
    if value == "~" {
        return Some(home);
    }
    value.strip_prefix("~/").map(|rest| home.join(rest))
}

/// Returns whether a char can be part of a simple file path token.
fn file_line_path_char(value: char) -> bool {
    !value.is_whitespace()
        && !matches!(
            value,
            ':' | '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | ',' | ';'
        )
}

/// Trims punctuation that often surrounds terminal path references.
fn file_line_trim_char(value: char) -> bool {
    matches!(
        value,
        '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | ','
    )
}

/// Trims punctuation that often follows terminal URL references.
fn url_trim_char(value: char) -> bool {
    matches!(
        value,
        '"' | '\'' | '`' | ')' | ']' | '}' | '>' | ',' | '.' | ';'
    )
}

/// 绘制可见终端 cell，适用于避免复制 alacritty grid。
fn paint_terminal(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: Rect,
    mode: gui_theme::ThemeMode,
    font_id: &FontId,
) {
    let paint_started_at = Instant::now();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, gui_theme::bg_for(mode));

    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let selection = content.selection;
    let cursor = content.cursor;
    let colors = content.colors;
    let default_bg = gui_theme::bg_for(mode);
    // 背景必须位于所有文字、光标和装饰之下：先占位，最后统一填入合并后的背景矩形。
    // 不能在背景段结束时直接绘制：那时同一段内较早的文字已经画过，会被背景盖住。
    let bg_slot = painter.add(egui::Shape::Noop);
    let mut bg_shapes: Vec<egui::Shape> = Vec::new();
    // 同一行 ASCII cell 合并成一个多 section LayoutJob；同色相邻背景合并成一个矩形。
    let mut text_run: Option<TerminalTextRun> = None;
    let mut bg_run: Option<TerminalBgRun> = None;
    let mut visible_cells = 0u64;
    let mut text_cells = 0u64;
    let mut bg_cells = 0u64;
    let mut bg_rects = 0u64;
    let mut text_runs = 0u64;
    let mut joined_text_cells = 0u64;
    let mut cell_text_calls = 0u64;
    let cell_size = Vec2::new(backend.size.cell_width, backend.size.cell_height);

    for indexed in content.display_iter {
        let cell = indexed.cell;
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let line = indexed.point.line.0 + display_offset;
        if line < 0 {
            continue;
        }
        let column = indexed.point.column.0;
        let x = rect.left() + backend.size.cell_width * column as f32;
        let y = rect.top() + backend.size.cell_height * line as f32;
        if y > rect.bottom() {
            continue;
        }
        visible_cells += 1;
        let width_cells = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let cell_rect = Rect::from_min_size(
            Pos2::new(x, y),
            Vec2::new(cell_width(cell, backend.size.cell_width), cell_size.y),
        );
        let selected = selection.is_some_and(|range| range.contains(indexed.point));
        let (fg, bg) = terminal_cell_colors(cell, selected, colors, mode);
        if bg != default_bg {
            bg_cells += 1;
            match bg_run.as_mut() {
                Some(run) if run.line == line && run.next_column == column && run.color == bg => {
                    run.next_column = column + width_cells;
                }
                _ => {
                    bg_rects += u64::from(push_terminal_bg_run(
                        &mut bg_shapes,
                        rect,
                        cell_size,
                        bg_run.take(),
                    ));
                    bg_run = Some(TerminalBgRun {
                        line,
                        start_column: column,
                        next_column: column + width_cells,
                        color: bg,
                    });
                }
            }
        }
        let has_zerowidth = cell.zerowidth().is_some_and(|marks| !marks.is_empty());
        if cell.c != ' ' && cell.c != '\t' && !cell.flags.contains(Flags::HIDDEN) {
            text_cells += 1;
            text_cells += cell.zerowidth().map_or(0, |marks| marks.len() as u64);
        }
        if cursor.point == indexed.point && cursor.shape != CursorShape::Hidden {
            paint_terminal_cursor(&painter, cell_rect, cursor.shape, fg);
        }
        let glyph = if cell.flags.contains(Flags::HIDDEN) {
            ' '
        } else {
            cell.c
        };
        let joinable = backend.size.ascii_text_runs
            && width_cells == 1
            && !has_zerowidth
            && (glyph == ' ' || glyph.is_ascii_graphic());
        if joinable {
            let continues = text_run
                .as_ref()
                .is_some_and(|run| run.line == line && run.next_column == column);
            if !continues {
                text_runs += u64::from(paint_terminal_text_run(
                    &painter,
                    rect,
                    cell_size,
                    text_run.take(),
                ));
            }
            // 行首空白只占背景，不必开启文本段。
            if glyph != ' ' || continues {
                let run = text_run.get_or_insert_with(|| TerminalTextRun {
                    line,
                    start_column: column,
                    next_column: column,
                    job: egui::text::LayoutJob::default(),
                    font_id: font_id.clone(),
                });
                run.push(glyph, fg);
                run.next_column = column + 1;
                joined_text_cells += 1;
            }
        } else {
            text_runs += u64::from(paint_terminal_text_run(
                &painter,
                rect,
                cell_size,
                text_run.take(),
            ));
            cell_text_calls += paint_terminal_cell_text(&painter, cell, x, y, font_id, fg);
        }
        paint_terminal_decoration(&painter, cell, cell_rect, fg);
    }
    text_runs += u64::from(paint_terminal_text_run(
        &painter,
        rect,
        cell_size,
        text_run.take(),
    ));
    bg_rects += u64::from(push_terminal_bg_run(
        &mut bg_shapes,
        rect,
        cell_size,
        bg_run.take(),
    ));
    painter.set(bg_slot, egui::Shape::Vec(bg_shapes));
    crate::gui::perf_log::add("terminal.paint_bg_rects", bg_rects);
    crate::gui::perf_log::count("terminal.paint");
    crate::gui::perf_log::add("terminal.paint_cells", visible_cells);
    crate::gui::perf_log::add("terminal.paint_text_cells", text_cells);
    crate::gui::perf_log::add("terminal.paint_bg_cells", bg_cells);
    crate::gui::perf_log::add("terminal.paint_text_runs", text_runs);
    crate::gui::perf_log::add("terminal.paint_joined_text_cells", joined_text_cells);
    crate::gui::perf_log::add("terminal.paint_cell_text_calls", cell_text_calls);
    if backend.size.ascii_text_runs {
        crate::gui::perf_log::count("terminal.paint_ascii_runs_enabled");
    } else {
        crate::gui::perf_log::count("terminal.paint_ascii_runs_disabled");
    }
    crate::gui::perf_log::duration_us("terminal.paint_us", paint_started_at.elapsed());
}

/// 一行内连续 ASCII cell 组成的待绘制文本段。
///
/// 适用场景：减少 egui 文本布局次数。示例：一行 120 个彩色 ASCII -> 一个 LayoutJob、多个 section。
struct TerminalTextRun {
    /// viewport 行号。
    line: i32,
    /// 文本段首列。
    start_column: usize,
    /// 下一个可接续的列。
    next_column: usize,
    /// 已累积的多颜色排版任务。
    job: egui::text::LayoutJob,
    /// 终端字体。
    font_id: FontId,
}

impl TerminalTextRun {
    /// 追加一个 cell 字符；与上一个 section 同色时只扩展字节范围。
    fn push(&mut self, glyph: char, color: Color32) {
        let start = egui::text::ByteIndex(self.job.text.len());
        self.job.text.push(glyph);
        let end = egui::text::ByteIndex(self.job.text.len());
        if let Some(section) = self.job.sections.last_mut()
            && section.format.color == color
            && section.byte_range.end == start
        {
            section.byte_range.end = end;
            return;
        }
        self.job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: start..end,
            format: egui::TextFormat {
                font_id: self.font_id.clone(),
                color,
                ..Default::default()
            },
        });
    }
}

/// 一行内连续同色背景 cell。
struct TerminalBgRun {
    /// viewport 行号。
    line: i32,
    /// 首列。
    start_column: usize,
    /// 下一个可接续的列。
    next_column: usize,
    /// 背景色。
    color: Color32,
}

/// 收集一段合并后的背景矩形，返回是否产生矩形。
fn push_terminal_bg_run(
    shapes: &mut Vec<egui::Shape>,
    rect: Rect,
    cell_size: Vec2,
    run: Option<TerminalBgRun>,
) -> bool {
    let Some(run) = run else {
        return false;
    };
    let min = Pos2::new(
        rect.left() + cell_size.x * run.start_column as f32,
        rect.top() + cell_size.y * run.line as f32,
    );
    let size = Vec2::new(
        cell_size.x * (run.next_column - run.start_column) as f32,
        cell_size.y,
    );
    shapes.push(egui::Shape::rect_filled(
        Rect::from_min_size(min, size),
        0.0,
        run.color,
    ));
    true
}

/// 排版并绘制一个文本段，返回是否实际绘制。
///
/// 触发条件：终端单帧有大量可见字符。
/// 不能逐 cell 画 ASCII：egui 每次 text 都会单独布局并生成网格。
/// 防止回归：Agent 输出高频刷新时产生海量 LayoutJob。
fn paint_terminal_text_run(
    painter: &egui::Painter,
    rect: Rect,
    cell_size: Vec2,
    run: Option<TerminalTextRun>,
) -> bool {
    let Some(mut run) = run else {
        return false;
    };
    // 行尾空白不需要排版。
    let trimmed = run.job.text.trim_end_matches(' ').len();
    if trimmed == 0 {
        return false;
    }
    run.job.text.truncate(trimmed);
    run.job.sections.retain_mut(|section| {
        section.byte_range.end = section.byte_range.end.min(egui::text::ByteIndex(trimmed));
        section.byte_range.start < section.byte_range.end
    });
    run.job.wrap.max_width = f32::INFINITY;
    run.job.break_on_newline = false;
    let galley = painter.layout_job(run.job);
    painter.galley(
        Pos2::new(
            rect.left() + cell_size.x * run.start_column as f32,
            rect.top() + cell_size.y * run.line as f32,
        ),
        galley,
        gui_theme::text(),
    );
    true
}

/// 绘制不能安全合并的单个终端 cell。
fn paint_terminal_cell_text(
    painter: &egui::Painter,
    cell: &Cell,
    x: f32,
    y: f32,
    font_id: &FontId,
    color: egui::Color32,
) -> u64 {
    if cell.c == ' ' || cell.c == '\t' || cell.flags.contains(Flags::HIDDEN) {
        return 0;
    }
    let mut calls = 1;
    painter.text(
        Pos2::new(x, y),
        Align2::LEFT_TOP,
        cell.c.to_string(),
        font_id.clone(),
        color,
    );
    for mark in cell.zerowidth().unwrap_or_default() {
        calls += 1;
        painter.text(
            Pos2::new(x, y),
            Align2::LEFT_TOP,
            mark.to_string(),
            font_id.clone(),
            color,
        );
    }
    calls
}

/// Returns the visual width for a terminal cell.
fn cell_width(cell: &Cell, base_width: f32) -> f32 {
    if cell.flags.contains(Flags::WIDE_CHAR) {
        base_width * 2.0
    } else {
        base_width
    }
}

/// Paints the cursor shape requested by alacritty.
fn paint_terminal_cursor(
    painter: &egui::Painter,
    rect: Rect,
    shape: CursorShape,
    color: egui::Color32,
) {
    match shape {
        CursorShape::Block => {
            painter.rect_filled(rect, 0.0, color.linear_multiply(0.55));
        }
        CursorShape::HollowBlock => {
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
        CursorShape::Underline => {
            painter.line_segment(
                [rect.left_bottom(), rect.right_bottom()],
                Stroke::new(2.0, color),
            );
        }
        CursorShape::Beam => {
            painter.line_segment(
                [rect.left_top(), rect.left_bottom()],
                Stroke::new(2.0, color),
            );
        }
        CursorShape::Hidden => {}
    }
}

/// Resolves foreground and background for a terminal cell.
fn terminal_cell_colors(
    cell: &Cell,
    selected: bool,
    colors: &alacritty_terminal::term::color::Colors,
    mode: gui_theme::ThemeMode,
) -> (egui::Color32, egui::Color32) {
    let mut fg = terminal_ansi_color(cell.fg, cell.flags, colors, mode);
    let mut bg = terminal_ansi_color(cell.bg, Flags::empty(), colors, mode);
    if cell.flags.intersects(Flags::DIM | Flags::DIM_BOLD) {
        fg = fg.linear_multiply(0.7);
    }
    if selected || cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    (fg, bg)
}

/// Paints underline, strikeout, and other simple terminal text decorations.
fn paint_terminal_decoration(
    painter: &egui::Painter,
    cell: &Cell,
    rect: Rect,
    color: egui::Color32,
) {
    if cell.flags.intersects(Flags::ALL_UNDERLINES) {
        let y = rect.bottom() - 2.0;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, color),
        );
    }
    if cell.flags.contains(Flags::STRIKEOUT) {
        let y = rect.center().y;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, color),
        );
    }
}

/// Resolves alacritty ANSI colors to the current gsdv palette.
fn terminal_ansi_color(
    color: Color,
    _flags: Flags,
    _colors: &alacritty_terminal::term::color::Colors,
    mode: gui_theme::ThemeMode,
) -> egui::Color32 {
    match color {
        Color::Spec(rgb) => rgb_color(rgb),
        // Codex 会用 Cyan 样式渲染附件占位符。
        // 触发条件：直接 renderer 读取到的 alacritty 动态色表可能偏灰。
        // 不能走普通动态色表路径：产品主题需要稳定的附件强调色。
        // 防止 [Image #1] 这类 TUI span 在 renderer 改造后变得发白。
        Color::Indexed(index) => indexed_terminal_color(index, mode),
        Color::Named(named) => named_terminal_color(named, mode),
    }
}

/// Converts vte RGB colors to egui colors.
fn rgb_color(rgb: Rgb) -> egui::Color32 {
    egui::Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

/// Resolves named terminal colors from the gsdv theme.
fn named_terminal_color(named: NamedColor, mode: gui_theme::ThemeMode) -> egui::Color32 {
    match named {
        NamedColor::Foreground | NamedColor::BrightForeground => gui_theme::terminal_text_for(mode),
        NamedColor::Background => gui_theme::bg_for(mode),
        NamedColor::Cursor => gui_theme::terminal_text_for(mode),
        NamedColor::Black => gui_theme::bg_for(mode),
        NamedColor::Red | NamedColor::BrightRed | NamedColor::DimRed => gui_theme::danger_for(mode),
        NamedColor::Green | NamedColor::BrightGreen | NamedColor::DimGreen => {
            gui_theme::success_for(mode)
        }
        NamedColor::Yellow | NamedColor::BrightYellow | NamedColor::DimYellow => {
            gui_theme::warning_for(mode)
        }
        NamedColor::Blue | NamedColor::BrightBlue | NamedColor::DimBlue => {
            gui_theme::primary_for(mode)
        }
        NamedColor::White | NamedColor::DimWhite => gui_theme::terminal_white_for(mode),
        NamedColor::BrightWhite => gui_theme::terminal_bright_white_for(mode),
        NamedColor::BrightBlack | NamedColor::DimBlack | NamedColor::DimForeground => {
            gui_theme::muted_for(mode)
        }
        NamedColor::Magenta => terminal_magenta_for(mode),
        NamedColor::BrightMagenta => terminal_bright_magenta_for(mode),
        NamedColor::DimMagenta => terminal_dim_magenta_for(mode),
        NamedColor::Cyan => terminal_cyan_for(mode),
        NamedColor::BrightCyan => terminal_bright_cyan_for(mode),
        NamedColor::DimCyan => terminal_dim_cyan_for(mode),
    }
}

/// Resolves 256-color palette indexes for terminal applications.
fn indexed_terminal_color(index: u8, mode: gui_theme::ThemeMode) -> egui::Color32 {
    if let Some(color) = terminal_color(index as usize, mode) {
        return color;
    }
    match index {
        16..=231 => {
            let value = index - 16;
            let r = xterm_color_component(value / 36);
            let g = xterm_color_component((value / 6) % 6);
            let b = xterm_color_component(value % 6);
            egui::Color32::from_rgb(r, g, b)
        }
        232..=255 => {
            let value = 8 + (index - 232) * 10;
            egui::Color32::from_gray(value)
        }
        _ => gui_theme::terminal_text_for(mode),
    }
}

/// Converts one xterm 6x6x6 color cube component.
fn xterm_color_component(value: u8) -> u8 {
    if value == 0 { 0 } else { 55 + value * 40 }
}

/// 返回当前主题的 terminal magenta。
fn terminal_magenta_for(mode: gui_theme::ThemeMode) -> egui::Color32 {
    match mode {
        gui_theme::ThemeMode::Light | gui_theme::ThemeMode::Dark => {
            egui::Color32::from_rgb(0xAA, 0x75, 0x9F)
        }
    }
}

/// 返回兼容既有主题的 bright magenta。
fn terminal_bright_magenta_for(mode: gui_theme::ThemeMode) -> egui::Color32 {
    match mode {
        gui_theme::ThemeMode::Light | gui_theme::ThemeMode::Dark => {
            egui::Color32::from_rgb(0xC2, 0x8C, 0xB8)
        }
    }
}

/// 返回兼容既有主题的 dim magenta。
fn terminal_dim_magenta_for(mode: gui_theme::ThemeMode) -> egui::Color32 {
    match mode {
        gui_theme::ThemeMode::Light | gui_theme::ThemeMode::Dark => {
            egui::Color32::from_rgb(0x70, 0x4D, 0x68)
        }
    }
}

/// 返回当前主题的 terminal cyan。
fn terminal_cyan_for(mode: gui_theme::ThemeMode) -> egui::Color32 {
    match mode {
        gui_theme::ThemeMode::Light | gui_theme::ThemeMode::Dark => {
            egui::Color32::from_rgb(0x75, 0xB5, 0xAA)
        }
    }
}

/// 返回兼容既有主题的 bright cyan。
fn terminal_bright_cyan_for(mode: gui_theme::ThemeMode) -> egui::Color32 {
    match mode {
        gui_theme::ThemeMode::Light | gui_theme::ThemeMode::Dark => {
            egui::Color32::from_rgb(0x93, 0xD3, 0xC3)
        }
    }
}

/// 返回兼容既有主题的 dim cyan。
fn terminal_dim_cyan_for(mode: gui_theme::ThemeMode) -> egui::Color32 {
    match mode {
        gui_theme::ThemeMode::Light | gui_theme::ThemeMode::Dark => {
            egui::Color32::from_rgb(0x4D, 0x77, 0x70)
        }
    }
}

impl TerminalHost for GuiTerminalHost {
    fn kind(&self) -> TerminalSurfaceKind {
        self.kind
    }

    fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    fn summary(&self) -> TerminalHostSummary {
        let terminal_title = self
            .runtime_state
            .lock()
            .ok()
            .and_then(|state| state.terminal_title.clone());
        match self.kind {
            TerminalSurfaceKind::Agent => TerminalHostSummary {
                title: terminal_title
                    .as_ref()
                    .filter(|title| !title.trim().is_empty())
                    .map(|title| format!("Agent: {} · {title}", self.agent_title))
                    .unwrap_or_else(|| format!("Agent: {}", self.agent_title)),
                description: format!(
                    "Terminal-hosted {} session for {}.",
                    self.agent_title, self.workspace_name
                ),
                footer: match (&self.session_id, self.activity) {
                    (Some(session), WorkspaceActivity::Busy) => format!("session {session} · busy"),
                    (Some(session), WorkspaceActivity::Idle) => format!("session {session} · idle"),
                    (Some(session), WorkspaceActivity::Error) => {
                        format!("session {session} · request failed")
                    }
                    (Some(session), WorkspaceActivity::Unknown) => {
                        format!("session {session} · status unknown")
                    }
                    (None, _) => "no known session yet".to_string(),
                },
            },
            TerminalSurfaceKind::Workspace => TerminalHostSummary {
                title: "Workspace Terminal".to_string(),
                description: format!("Persistent shell for {}.", self.workspace_name),
                footer: format!("cwd {}", self.workspace_root.display()),
            },
            TerminalSurfaceKind::Helix => TerminalHostSummary {
                title: "Helix".to_string(),
                description: format!("Helix editor for {}.", self.workspace_name),
                footer: format!("cwd {}", self.workspace_root.display()),
            },
        }
    }
}

impl GuiTerminalHost {
    /// Read the provider's OSC run-state on StateChanged. Example: Thinking -> true.
    pub(super) fn codex_nmk_turn_running(&self) -> bool {
        self.runtime_state.lock().ok().is_some_and(|state| {
            matches!(
                state.terminal_title.as_deref(),
                Some("Starting" | "Working" | "Thinking" | "Waiting")
            )
        })
    }
}

fn terminal_command(workspace: &TerminalWorkspaceMetadata, kind: TerminalSurfaceKind) -> String {
    match kind {
        TerminalSurfaceKind::Agent => workspace.agent_kind.command().to_string(),
        TerminalSurfaceKind::Workspace => workspace_terminal_command(),
        TerminalSurfaceKind::Helix => "hx".to_string(),
    }
}

/// 返回 workspace terminal 的启动命令，适用于跨平台 shell 兜底。
fn workspace_terminal_command() -> String {
    workspace_terminal_command_from_env(std::env::var_os("SHELL"), cfg!(target_os = "windows"))
}

/// 从环境变量解析 workspace terminal 命令，便于覆盖 Windows 缺 SHELL 的场景。
fn workspace_terminal_command_from_env(shell: Option<OsString>, is_windows: bool) -> String {
    if let Some(shell) = non_empty_os_string(shell) {
        return shell.to_string_lossy().to_string();
    }
    if is_windows {
        return "powershell".to_string();
    }
    "/bin/bash".to_string()
}

/// 过滤空环境变量，避免空 SHELL 被当成可执行程序。
fn non_empty_os_string(value: Option<OsString>) -> Option<OsString> {
    value.filter(|value| !value.as_os_str().is_empty())
}

/// Builds PTY command arguments. Example: Claude provider `work` -> `--settings …/work.json`.
fn terminal_args(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
    _id: u64,
    agent_launch: &AgentLaunchConfig,
    agent_session_id: Option<&str>,
) -> Result<Vec<String>> {
    match kind {
        TerminalSurfaceKind::Agent => {
            let resume_cwd = terminal_working_directory(workspace, kind);
            let mut args = agent_launch.args_for(
                workspace.agent_kind,
                agent_session_id,
                workspace.agent_model.as_deref(),
                workspace.agent_model_provider.as_deref(),
                workspace.agent_effort.as_deref(),
                workspace.agent_fast_mode,
                Some(resume_cwd.as_path()),
            );
            if workspace.agent_kind == AgentKind::Claude
                && let Some(provider) = workspace.agent_model_provider.as_deref()
            {
                let settings = super::claude_provider::settings_arg(provider)?;
                args.extend(["--settings".to_owned(), settings]);
            }
            Ok(args)
        }
        TerminalSurfaceKind::Workspace | TerminalSurfaceKind::Helix => Ok(Vec::new()),
    }
}

fn terminal_working_directory(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
) -> PathBuf {
    if kind == TerminalSurfaceKind::Agent
        && let Some(work_dir) = workspace
            .agent_work_dir
            .as_ref()
            .filter(|path| path.is_dir())
    {
        return work_dir.clone();
    }
    workspace.path.clone()
}

fn terminal_env(
    workspace: &TerminalWorkspaceMetadata,
    kind: TerminalSurfaceKind,
    network_settings: &NetworkSettings,
) -> HashMap<String, String> {
    let mut env = network_settings
        .env_vars()
        .into_iter()
        .collect::<HashMap<_, _>>();
    if let Some(gws) = data::ensure_workspace_store_dir(&workspace.path) {
        env.insert("GWS".to_string(), gws.display().to_string());
    }
    env.insert("GSDV_HOOK_ENDPOINT".to_string(), hook::app_hook_endpoint());
    // agent 要能调用 `gsdv panel` / `gsdv watch`：注入可执行文件路径，并把指向它的 shim 目录放进 PATH。
    if let Ok(exe) = std::env::current_exe() {
        env.insert("GSDV_BIN".to_string(), exe.display().to_string());
    }
    if let Some(dir) = hook::gsdv_shim_dir()
        && let Some(path) = hook::path_with_prefix(&dir, std::env::var_os("PATH").as_deref())
    {
        env.insert("PATH".to_string(), path);
    }
    // Live Panel 归属：面板挂到发起它的 workspace。
    let terminal = match kind {
        TerminalSurfaceKind::Agent => format!("agent:{}", workspace.agent_id),
        TerminalSurfaceKind::Workspace => "workspace".to_string(),
        TerminalSurfaceKind::Helix => "helix".to_string(),
    };
    env.insert(
        crate::gui::panel::client::PANEL_SCOPE_ENV.to_string(),
        crate::gui::panel::host::scope_value(&workspace.path, &terminal),
    );
    env.insert(
        "GSDV_WORKSPACE_DIR".to_string(),
        workspace.path.display().to_string(),
    );
    if kind == TerminalSurfaceKind::Agent {
        env.insert("GSDV_AGENT_ID".to_string(), workspace.agent_id.clone());
        env.insert(
            "GSDV_AGENT_KIND".to_string(),
            workspace.agent_kind.env_name().to_string(),
        );
    }
    env
}

/// Detect when the interactive CLI has entered character mode, e.g. Codex disables canonical input and echo.
#[cfg(unix)]
fn node_tty_ready(file: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    let mut attributes = std::mem::MaybeUninit::<libc::termios>::uninit();
    // tcgetattr initializes the termios buffer on success; an unusable descriptor cannot become ready.
    unsafe {
        libc::tcgetattr(file.as_raw_fd(), attributes.as_mut_ptr()) != 0
            || attributes.assume_init().c_lflag & (libc::ICANON | libc::ECHO) == 0
    }
}

fn spawn_backend_with_env(
    id: u64,
    egui_ctx: egui::Context,
    event_tx: UnboundedSender<(u64, PtyEvent)>,
    settings: BackendSettings,
    env: HashMap<String, String>,
) -> Result<TerminalBackend> {
    TerminalBackend::new(id, egui_ctx, event_tx, settings, env)
}

fn helix_args(spec: &HelixLaunchSpec) -> Vec<String> {
    let config_path = std::env::current_exe()
        .ok()
        .and_then(|exe| hook::write_helix_hook_config(&hook::app_hook_endpoint(), &exe).ok());
    let mut args = vec![
        "--working-dir".to_string(),
        spec.workdir.display().to_string(),
    ];
    if let Some(config_path) = config_path {
        args.push("--config".to_string());
        args.push(config_path.display().to_string());
    }
    let target = match (&spec.file, spec.line) {
        (Some(file), Some(line)) => format!("{}:{line}:1", file.display()),
        (Some(file), None) => file.display().to_string(),
        (None, _) => spec.workdir.display().to_string(),
    };
    args.push(target);
    args
}

fn command_display(shell: &str, args: &[String]) -> String {
    std::iter::once(shell)
        .chain(args.iter().map(String::as_str))
        .map(shell_quote)
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    if value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b'-' | b'.' | b'/' | b':' | b'=' | b'@')
    }) {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn exit_status_label(code: i32) -> String {
    format!("exit code {code}")
}

fn terminal_font(size: f32, kind: TerminalSurfaceKind) -> FontId {
    FontId::new(clamped_terminal_font_size(size), font_family(kind))
}

fn clamped_terminal_font_size(size: f32) -> f32 {
    size.clamp(9.0, 28.0)
}

fn font_family(kind: TerminalSurfaceKind) -> FontFamily {
    match kind {
        TerminalSurfaceKind::Agent => gui_theme::agent_system_font_family(),
        TerminalSurfaceKind::Workspace | TerminalSurfaceKind::Helix => {
            gui_theme::terminal_system_font_family()
        }
    }
}

fn terminal_query_rgb(
    index: usize,
    colors: &terminal_color_table::Colors,
    mode: gui_theme::ThemeMode,
) -> Option<Rgb> {
    if index < terminal_color_table::COUNT
        && let Some(rgb) = colors[index]
    {
        return Some(rgb);
    }
    let color = if index <= 255 {
        indexed_terminal_color(index as u8, mode)
    } else {
        terminal_color(index, mode)?
    };
    Some(Rgb {
        r: color.r(),
        g: color.g(),
        b: color.b(),
    })
}

fn terminal_color(index: usize, mode: gui_theme::ThemeMode) -> Option<egui::Color32> {
    match index {
        TERMINAL_FOREGROUND_COLOR_INDEX => Some(gui_theme::terminal_text_for(mode)),
        TERMINAL_BACKGROUND_COLOR_INDEX => Some(gui_theme::bg_for(mode)),
        TERMINAL_CURSOR_COLOR_INDEX => Some(gui_theme::terminal_text_for(mode)),
        0 => Some(gui_theme::bg_for(mode)),
        1 | 9 => Some(gui_theme::danger_for(mode)),
        2 | 10 => Some(gui_theme::success_for(mode)),
        3 | 11 => Some(gui_theme::warning_for(mode)),
        4 | 12 => Some(gui_theme::primary_for(mode)),
        5 | 13 => Some(terminal_magenta_for(mode)),
        6 | 14 => Some(terminal_cyan_for(mode)),
        7 => Some(gui_theme::terminal_white_for(mode)),
        8 => Some(gui_theme::muted_for(mode)),
        15 => Some(gui_theme::terminal_bright_white_for(mode)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "terminal_host_test.rs"]
mod terminal_host_test;

#[cfg(test)]
#[path = "terminal_paint_test.rs"]
mod terminal_paint_test;
