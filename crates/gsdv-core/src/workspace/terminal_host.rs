use crate::agent::{AgentKind, AgentLaunchConfig};
use crate::data::{self, NetworkSettings, ThemeMode, WorkspaceActivity};
use crate::workspace::palette::{self, Rgba};
/// Signal that a terminal frame is ready, e.g. PTY output → wake the active frontend.
pub type TerminalWake = Arc<dyn Fn() + Send + Sync>;
use crate::pty_events::{PtySignal, TerminalEventProxy};
use crate::status_pty::StatusPty;
pub use crate::terminal_launch::{HelixLaunchSpec, TerminalSurfaceKind, TerminalWorkspaceMetadata};
use crate::terminal_launch::{
    helix_args, terminal_args, terminal_command, terminal_env, terminal_working_directory,
};
use alacritty_terminal::event::{Event as PtyEvent, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color as terminal_color_table;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, Rgb, StdSyncHandler};
use anyhow::Result;
use crossterm::event::{KeyModifiers, MouseEventKind};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;

// alacritty_terminal emits ColorRequest with its internal dynamic color indexes:
// 256 = default foreground, 257 = default background, 258 = cursor.
// The reply uses the xterm OSC dynamic color protocol: OSC 10/11/12 ; rgb:... ST.

// The shared `Surface` suffix names which terminal surface owns the input.

pub use crate::session_stream::{TerminalSessionMetadata, TerminalSessionSource};

pub struct WorkspaceTerminalHost {
    pub kind: TerminalSurfaceKind,
    pub workspace_root: PathBuf,
    /// Relative Agent output paths are checked against these roots in order.
    pub terminal_output_roots: Vec<PathBuf>,
    pub workspace_name: String,
    pub agent_title: String,
    pub session_id: Option<String>,
    pub helix_spec: Option<HelixLaunchSpec>,
    pub launched_with_resume: bool,
    /// Launch id this Agent slot process got (`GSDV_AGENT_LAUNCH`), e.g. Some("4242-7"); None for
    /// NMK nodes, shells and Helix.
    pub launch_id: Option<String>,
    pub backend: TerminalBackend,
    /// terminal runtime 独立消费 PTY 后写入的轻量 UI 状态。
    pub runtime_state: Arc<Mutex<TerminalRuntimeState>>,
    /// 当前主题，供 terminal runtime 回复 OSC dynamic color query。
    pub runtime_theme_mode: Arc<Mutex<ThemeMode>>,
    /// 本机字符界面输出订阅的轻量变化信号。
    pub tui_output_tx: watch::Sender<u64>,
    /// Web 客户端订阅当前 Agent 时使用的轻量变化信号。
    pub remote_output_tx: watch::Sender<u64>,
    /// Provider/session metadata shared with the lightweight Web session stream.
    pub session_metadata: Arc<Mutex<TerminalSessionMetadata>>,
    /// Drop 时是否把 shell 历史写回 sidecar；关闭 workspace 时置 false。
    persist_history: bool,
}

/// 从 egui 布局和字体指标推导出的运行时终端尺寸。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalSize {
    /// 单个 cell 的 egui 物理点宽度。
    pub cell_width: f32,
    /// 单个 cell 的 egui 物理点高度。
    pub cell_height: f32,
    /// 当前字体是否允许把 ASCII 文本合并成一段绘制。
    pub ascii_text_runs: bool,
    /// 可见终端列数。
    pub cols: u16,
    /// 可见终端行数。
    pub lines: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            cell_width: 8.0,
            cell_height: 16.0,
            ascii_text_runs: false,
            cols: 80,
            lines: 24,
        }
    }
}

impl TerminalBackend {
    /// Schedule a frame while painting transient terminal state, e.g. a bell flash.
    pub fn request_repaint(&self) {
        (self.wake)();
    }

    /// 按 terminal grid 尺寸同步 emulator 和底层 PTY。
    pub fn resize_cells(&mut self, cols: u16, lines: u16) {
        let next = TerminalSize {
            cols,
            lines,

            ..self.size
        };
        self.apply_resize(next);
    }
}

/// What an NMK agent launch adds to its CLI, e.g. m1: its role prompt, role M, its process
/// env and the nudge as first prompt.
pub struct NmkLaunch<'a> {
    /// Developer instructions: one line of who it is and the file with its role, e.g. "你是 gsdv NMK 的
    /// M：m1 … Read this first: /…/prompts/m1.md …".
    pub role_prompt: &'a str,
    /// Its role, which picks the Codex subagent flags, e.g. M.
    pub role: crate::nmk_ledger::AgentRole,
    /// Process env, e.g. {GSDV_NMK_PROC: "…", TMPDIR: "…"}.
    pub env: HashMap<String, String>,
    /// A first user turn, e.g. Some("看看 inbox：…") for an M; None starts without a turn.
    pub first_prompt: Option<&'a str>,
}

/// Most K an M runs at once; Codex adds the M's own thread, so its session holds 21.
const MAX_K_PER_M: u32 = 20;

/// Codex subagent flags of an NMK role: only an M runs subagents (its K, one level deep); N
/// and the main dialogue must not bypass their M with their own.
/// Example: M -> ["-c", "agents.enabled=true", "-c",
/// "agents.max_concurrent_threads_per_session=20", "-c", "agents.max_depth=1"]; N ->
/// ["-c", "agents.enabled=false"].
fn codex_agents_args(role: crate::nmk_ledger::AgentRole) -> Vec<String> {
    use crate::nmk_ledger::AgentRole;
    let settings = match role {
        AgentRole::M => vec![
            "agents.enabled=true".to_owned(),
            format!("agents.max_concurrent_threads_per_session={MAX_K_PER_M}"),
            "agents.max_depth=1".to_owned(),
        ],
        AgentRole::N | AgentRole::Main => vec!["agents.enabled=false".to_owned()],
    };
    settings
        .into_iter()
        .flat_map(|setting| ["-c".to_owned(), setting])
        .collect()
}

impl WorkspaceTerminalHost {
    /// Launch a terminal, optionally as an NMK agent. Example: resumed K keeps its own thread.
    pub fn spawn_with_agent_session(
        wake: TerminalWake,
        workspace: &TerminalWorkspaceMetadata,
        kind: TerminalSurfaceKind,
        agent_launch: &AgentLaunchConfig,
        network_settings: &NetworkSettings,

        theme_mode: ThemeMode,
        runtime_handle: Handle,
        event_sink: TerminalRuntimeEventSink,
        agent_session_id: Option<&str>,
        node: Option<NmkLaunch<'_>>,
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
        // A new Codex session that replaces one of another provider is told where the old
        // record is (Claude resumes across providers, so it never needs one).
        let continue_note = (kind == TerminalSurfaceKind::Agent
            && workspace.agent_kind == AgentKind::Codex
            && agent_session_id.is_none())
        .then(|| crate::terminal_launch::continue_note(&workspace.continue_sessions))
        .flatten();
        // The one place gsdv's developer instructions go, for NMK agents and plain agents
        // alike, inline: the role line, then the continue note, each naming a file. Codex gets them
        // after the user's own value (its `-c` replaces the config's); Claude appends them to
        // its system prompt.
        // Example: plain Codex after a switch -> `-c developer_instructions="<user>\n\n[gsdv] …"`.
        let instructions = [
            node.as_ref().map(|node| node.role_prompt),
            continue_note.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n");
        if !instructions.is_empty() {
            match workspace.agent_kind {
                AgentKind::Codex => args.extend([
                    "-c".to_owned(),
                    format!(
                        "developer_instructions={}",
                        serde_json::to_string(&crate::codex_config::with_user_instructions(
                            agent_launch,
                            &instructions,
                        ))?
                    ),
                ]),
                AgentKind::Claude => {
                    args.extend(["--append-system-prompt".to_owned(), instructions])
                }
            }
        }
        // Developer instructions alone start no turn: a plain agent gets a visible `goon` so it
        // starts on the note now.
        if node.is_none() && continue_note.is_some() {
            args.push("goon".to_owned());
        }
        if let Some(node) = node {
            env.extend(node.env);
            // Only this launch's own hook binds the agent; gsdv drops what a globally installed
            // one reports from below it.
            let exe = crate::self_exe::path()
                .map(std::path::Path::to_path_buf)
                .ok_or_else(|| std::io::Error::other("cannot resolve the gsdv executable"))?;
            let hook = format!(
                "{} agent-status-hook --nmk",
                crate::shell::shell_quote(&crate::install::agent_hook_shell_path(&exe))
            );
            match workspace.agent_kind {
                AgentKind::Codex => {
                    // `--no-daemon` comes from `CodexIntegration::args`: the embedded server
                    // inherits this agent's environment and working directory.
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
                        // Trust this session's folder for this launch only, so no trust
                        // prompt holds the agent.
                        "-c".to_owned(),
                        crate::agent::codex_trust_override(&terminal_working_directory(
                            workspace, kind,
                        )),
                    ]);
                    args.extend(codex_agents_args(node.role));
                    // The session registers through this launch's own SessionStart hook (at the
                    // first turn); every `gsdv nmk` call also carries CODEX_THREAD_ID.
                    args.extend(crate::install::codex_session_start_hook_args(&hook));
                }
                AgentKind::Claude => {
                    let hook = serde_json::json!([{"hooks":[{"type":"command","command":hook}]}]);
                    let settings = serde_json::json!({
                        "hooks": {
                            "SessionStart": hook,
                        },
                        // gsdv posts its nudge to the agent's inbox socket as a peer that attests
                        // no permission mode; a bypass session holds such a sender behind a
                        // review prompt by default. The node accepts its inbox (an explicit
                        // value wins over mode parity); a repository setting may still tighten.
                        "crossSessionInbound": "accept",
                    });
                    // 选了 Claude provider 时 args 里已有一个 `--settings <profile 路径>`。
                    // 为什么合并：同时传两个 --settings 时 Claude 的取舍不确定，可能让 nmk hook 或
                    // provider 之一失效；按"nmk 优先"合并成一份写进用户私有文件，凭据不进命令行。
                    let settings = match args.iter().position(|arg| arg == "--settings") {
                        Some(at) if at + 1 < args.len() => {
                            let profile = args.drain(at..at + 2).nth(1).unwrap_or_default();
                            crate::claude_provider::merged_settings_file(
                                &profile,
                                &settings,
                                &format!("nmk-{id}"),
                            )?
                        }
                        _ => settings.to_string(),
                    };
                    args.extend(["--settings".into(), settings])
                }
            }
            // The first user turn goes last, after every flag that takes a value, e.g.
            // `codex … resume <id> … "看看 inbox：…"`.
            if let Some(prompt) = node.first_prompt {
                args.push(prompt.to_owned());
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
            event_tx,
            BackendSettings {
                agent: kind == TerminalSurfaceKind::Agent,
                check_input_mode,
                shell,
                args,
                working_directory: Some(working_directory),
                wake,
                remote_output_tx: remote_output_tx.clone(),
                tui_output_tx: tui_output_tx.clone(),
                initial_history,
                runtime: runtime_handle.clone(),
            },
            env,
        )?;
        // A child may flush canonical input when it first enters raw mode, even after PTY creation,
        // so the node holds user input until then; this probe reports that moment. Probe only at
        // startup and use a weak file reference so closing a node cancels the probe.
        #[cfg(unix)]
        if let Some(tty) = &backend.startup_tty {
            let tty = Arc::downgrade(tty);
            let state = Arc::downgrade(&runtime_state);
            let ready = event_sink.clone();
            crate::task::spawn_on(&runtime_handle, async move {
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
            helix_spec: None,
            launched_with_resume,
            launch_id: workspace.launch_id.clone(),
            backend,
            runtime_state,
            runtime_theme_mode,
            tui_output_tx,
            remote_output_tx,
            session_metadata,
            persist_history: true,
        })
    }

    pub fn spawn_helix(
        wake: TerminalWake,
        workspace: &TerminalWorkspaceMetadata,
        spec: HelixLaunchSpec,
        network_settings: &NetworkSettings,

        theme_mode: ThemeMode,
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
            event_tx,
            BackendSettings {
                agent: false,
                check_input_mode: false,
                shell: "hx".to_string(),
                args,
                working_directory: Some(spec.workdir.clone()),
                wake,
                remote_output_tx: remote_output_tx.clone(),
                tui_output_tx: tui_output_tx.clone(),
                initial_history: None,
                runtime: runtime_handle.clone(),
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
            helix_spec: Some(spec),
            launched_with_resume: false,
            launch_id: None,
            backend,
            runtime_state,
            runtime_theme_mode,
            tui_output_tx,
            remote_output_tx,
            session_metadata,
            persist_history: true,
        })
    }
}

static TERMINAL_ID: AtomicU64 = AtomicU64::new(1);

const TERMINAL_SCROLLBACK_HISTORY_LINES: usize = 2_000;

pub const TERMINAL_BELL_FLASH_DURATION: Duration = Duration::from_millis(180);

const TERMINAL_FOREGROUND_COLOR_INDEX: usize = 256;

pub const TERMINAL_BACKGROUND_COLOR_INDEX: usize = 257;

const TERMINAL_CURSOR_COLOR_INDEX: usize = 258;

static UNHANDLED_PTY_EVENTS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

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
pub struct TerminalFileLineMatch {
    /// 匹配到的文件路径。
    pub path: PathBuf,
    /// 一基索引目标行号。
    pub line: usize,
    /// 可选结束行号，Helix 打开时当前只定位起始行。
    pub end_line: Option<usize>,
    /// token 起始列。
    pub start_column: usize,
    /// token 结束列，开区间。
    pub end_column: usize,
    /// 可见终端行号。
    pub visible_line: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalUrlMatch {
    /// 匹配到的完整 URL。
    pub url: String,
    /// URL 在当前可见行里的起始列。
    pub start_column: usize,
    /// URL 在当前可见行里的结束列。
    pub end_column: usize,
    /// URL 所在终端可见行。
    pub visible_line: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProcessExit {
    pub command: String,
    pub status: String,
    pub session_id: Option<String>,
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
    /// 退出状态等可见摘要状态发生变化。
    StateChanged,
    /// The agent's state changed, by its own report (OSC 7501) or its exit. Carried here, not
    /// sampled, so a turn shorter than a drain batch still shows both edges.
    Activity(WorkspaceActivity),
    /// bell、光标闪烁、鼠标 cursor dirty 等只需要重绘的变化。
    Repaint,
}

/// Terminal runtime 向外投递轻量通知的函数。
pub type TerminalRuntimeEventSink = Arc<dyn Fn(TerminalRuntimeEvent) + Send + Sync + 'static>;

/// 本机字符界面直接消费的 terminal 输出源。
///
/// 适用场景：`gsdv tui` 读取 emulator damage，不创建 Web 输出数据。
/// 示例：Codex 改写一行 -> `TerminalTuiUpdate::Rows`。
#[derive(Clone)]
pub struct TerminalTuiOutputSource {
    /// alacritty terminal grid 共享状态。
    term: Arc<FairMutex<Term<TerminalEventProxy>>>,
    /// 最新 UI 主题，用于生成 ANSI 样式。
    theme_mode: Arc<Mutex<ThemeMode>>,
    /// 本机字符界面专用输出变化序号。
    output_rx: watch::Receiver<u64>,
}

/// 本机字符界面当前可绘制的 terminal viewport。
pub type TerminalTuiFrame = termframe::term::TermFrame;

/// 本机字符界面消费 terminal damage 的增量编码状态（每个 pane 一份）。
pub type TerminalTuiOutputState = termframe::term::TermView;

/// 把 gsdv 主题应用到嵌入终端 cell 颜色。
///
/// 适用场景：TUI 编码 ANSI 行。示例：Dark 主题 -> GUI 实际绘制的 RGB（含 dim、inverse）。
struct TuiTermPalette(ThemeMode);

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
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        }
    }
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

/// terminal runtime 写入、UI 绘制读取的共享状态。
#[derive(Debug)]
pub struct TerminalRuntimeState {
    /// What the agent in it does, written only by the drainer: Running until its first status
    /// report, Unknown once the process ended.
    pub activity: WorkspaceActivity,
    /// The agent lists something below itself as working, e.g. a background command it waits for.
    pub children_working: bool,
    /// 终端 bell 闪烁效果持续到的时间。
    pub bell_flash_until: Option<Instant>,
    /// 子进程退出码。
    pub exited_status: Option<i32>,
    /// Agent 非零退出时留给 app 弹提示的摘要。
    pub abnormal_exit: Option<AgentProcessExit>,
    /// 隐藏终端收到但未能落到系统剪贴板的 OSC52 文本。
    pub pending_clipboard_text: Option<(term::ClipboardType, String)>,
}

impl Default for TerminalRuntimeState {
    /// A terminal whose process just started, e.g. Codex before its first report -> Running.
    fn default() -> Self {
        Self {
            activity: WorkspaceActivity::Running,
            children_working: false,
            bell_flash_until: None,
            exited_status: None,
            abnormal_exit: None,
            pending_clipboard_text: None,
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

/// [`TerminalTuiOutputSource::watch_changes`] 的守卫：drop 时停止通知。
pub struct TerminalTuiOutputWatch(tokio::task::AbortHandle);

impl Drop for TerminalTuiOutputWatch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// 持有 PTY 事件循环，并向 egui 暴露借用渲染入口。
pub struct TerminalBackend {
    /// Temporary descriptor for inspecting this NMK PTY before its first raw-mode input.
    #[cfg(unix)]
    pub startup_tty: Option<Arc<std::fs::File>>,
    /// egui focus memory 使用的稳定 widget id。
    pub id: u64,
    /// PTY reader 线程更新的共享终端状态。
    pub term: Arc<FairMutex<Term<TerminalEventProxy>>>,
    /// 写入 alacritty event loop 的字节和 resize 消息发送端。
    pub notifier: Notifier,
    /// 最近一次发送给 PTY 和 emulator 的终端尺寸。
    pub size: TerminalSize,
    /// terminal runtime 回复 TextAreaSizeRequest 使用的最新尺寸。
    pub runtime_size: Arc<Mutex<TerminalSize>>,
    /// PTY 内容变化是否允许唤醒 egui repaint。
    repaint_enabled: Arc<AtomicBool>,
    /// 终端本地动画和 PTY 事件共用的 FPS 控制器。
    wake: TerminalWake,
    /// What ends the child when this terminal closes: the PTY reader thread and the runtime the
    /// stop runs on; taken by the first shutdown. Off Unix alacritty's hangup is all there is.
    #[cfg(unix)]
    child_stop: Option<(PtyReader, Handle)>,
    /// Pid of the program started in the PTY (a session leader, so also its process group).
    #[cfg(unix)]
    child_pid: u32,
    /// The same child with its start time; None when it was gone right after its start.
    #[cfg(unix)]
    child: Option<crate::process_ancestry::ProcId>,
}

/// PTY reader thread of one terminal; it returns the event loop that owns the PTY and its child.
#[cfg(unix)]
type PtyReader = std::thread::JoinHandle<(
    EventLoop<StatusPty, TerminalEventProxy>,
    alacritty_terminal::event_loop::State,
)>;

impl Drop for TerminalBackend {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Drop for WorkspaceTerminalHost {
    fn drop(&mut self) {
        if self.kind != TerminalSurfaceKind::Workspace || !self.persist_history {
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
    /// Read the status reports of an agent, e.g. true for Codex, false for a shell.
    agent: bool,
    /// Watch termios until a new NMK terminal takes control of its input.
    check_input_mode: bool,
    /// Program to execute inside the PTY.
    shell: String,
    /// Arguments passed to the program.
    args: Vec<String>,
    /// Optional working directory for the child process.
    working_directory: Option<PathBuf>,
    /// 终端驱动 repaint 时使用的全局 FPS 控制器。
    wake: TerminalWake,
    /// Web terminal 订阅的 PTY 输出变化信号。
    remote_output_tx: watch::Sender<u64>,
    /// 本机字符界面订阅的 PTY 输出变化信号。
    tui_output_tx: watch::Sender<u64>,
    /// 子进程输出前先写入模拟器的历史文本快照。
    initial_history: Option<String>,
    /// Runtime that ends the child after the terminal closes.
    runtime: Handle,
}

/// Minimal terminal dimensions implementation accepted by alacritty.
struct AlacrittyTermSize {
    /// Number of terminal columns.
    cols: usize,
    /// Number of terminal rows.
    lines: usize,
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
    events: UnboundedReceiver<(u64, PtySignal)>,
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
    runtime_theme_mode: Arc<Mutex<ThemeMode>>,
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
    crate::task::spawn_on(
        &runtime_handle,
        drain_terminal_runtime_events_owned(drainer),
    );
}

/// 在 terminal runtime 协程内顺序消费原始 PTY event。
async fn drain_terminal_runtime_events_owned(mut drainer: TerminalRuntimeDrainer) {
    while let Some((_id, signal)) = drainer.events.recv().await {
        match signal {
            PtySignal::Terminal(event) => handle_terminal_runtime_event(&drainer, event),
            PtySignal::Activity(activity) => set_activity(&drainer, activity),
            PtySignal::Children(working) => {
                if let Ok(mut state) = drainer.runtime_state.lock() {
                    state.children_working = working;
                }
            }
        }
    }
}

/// 处理单个原始 PTY event，并只向 AppEvent 投递粗粒度 UI 通知。
fn handle_terminal_runtime_event(drainer: &TerminalRuntimeDrainer, event: PtyEvent) {
    match event {
        PtyEvent::Title(_) | PtyEvent::ResetTitle => {}
        PtyEvent::Wakeup => {
            crate::perf_log::count("terminal.drain.wakeup");
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Output);
        }
        PtyEvent::ColorRequest(index, formatter) => {
            let mode = drainer
                .runtime_theme_mode
                .lock()
                .map(|mode| *mode)
                .unwrap_or(ThemeMode::Dark);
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
            set_activity(drainer, WorkspaceActivity::Unknown);
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::StateChanged);
        }
        // The event loop ended. A child killed by a signal has no exit code, so no ChildExit
        // came before: without this the process would look alive forever.
        PtyEvent::Exit => {
            if let Ok(mut state) = drainer.runtime_state.lock()
                && state.exited_status.is_none()
            {
                state.exited_status = Some(KILLED_BY_SIGNAL);
                if drainer.kind == TerminalSurfaceKind::Agent {
                    state.abnormal_exit = Some(AgentProcessExit {
                        command: drainer.command.clone(),
                        status: exit_status_label(KILLED_BY_SIGNAL),
                        session_id: drainer.launched_session_id.clone(),
                    });
                }
            }
            set_activity(drainer, WorkspaceActivity::Unknown);
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::StateChanged);
        }
        PtyEvent::Bell => {
            if let Ok(mut state) = drainer.runtime_state.lock() {
                state.bell_flash_until = Some(Instant::now() + TERMINAL_BELL_FLASH_DURATION);
            }
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Repaint);
        }
        PtyEvent::MouseCursorDirty | PtyEvent::CursorBlinkingChange => {
            crate::perf_log::count("terminal.drain.repaint_only");
            emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Repaint);
        }
    }
}

/// Record what the agent does now and tell the app, in report order.
/// Example: Idle -> Busy -> one `Activity(Busy)` event; the same state again -> nothing.
fn set_activity(drainer: &TerminalRuntimeDrainer, activity: WorkspaceActivity) {
    if let Ok(mut state) = drainer.runtime_state.lock() {
        // What an exited process still had in the pipe says nothing any more.
        if state.activity == activity
            || state.exited_status.is_some() && activity != WorkspaceActivity::Unknown
        {
            return;
        }
        state.activity = activity;
    }
    emit_terminal_runtime_event(drainer, TerminalRuntimeEventKind::Activity(activity));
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
    mode: ThemeMode,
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
pub fn pty_event_kind(event: &PtyEvent) -> &'static str {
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
pub fn set_terminal_clipboard_text(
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

/// Removes padding cells from the end of a copied terminal line.
pub fn trim_trailing_spaces(text: &mut String) {
    let trimmed_len = text.trim_end_matches(' ').len();
    text.truncate(trimmed_len);
}

/// 构建嵌入式 terminal surface 使用的 alacritty 配置。
pub fn terminal_config() -> term::Config {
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
pub fn restored_terminal_history_bytes(history: &str) -> String {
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

/// egui 字体库里读取到的主终端字体指标。

/// 通过真实布局样本测得的 CJK fallback 指标。

/// 在后台完成终端路径 metadata 分类。
pub fn classify_terminal_output_path_click(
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
pub fn classify_tui_terminal_output_path_click(
    mut click: TerminalFileLineClick,
    workspace: TerminalWorkspaceMetadata,
) -> Option<TerminalOutputClick> {
    let roots = terminal_output_search_roots(&workspace);
    click.path = resolve_terminal_file_path_from_roots(&workspace.path, &click.path, &roots);
    classify_terminal_output_path_click(click)
}

/// Reads visible text for composer readiness, e.g. a Codex prompt and its cursor row.
fn terminal_visible_text_snapshot(backend: &TerminalBackend) -> (Vec<String>, Option<usize>) {
    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let line_count = backend.size.lines as usize;
    let col_count = backend.size.cols as usize;
    let mut cells = vec![vec![' '; col_count]; line_count];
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
        }
    }
    let lines = cells
        .into_iter()
        .map(|mut row| {
            while row.last() == Some(&' ') {
                row.pop();
            }
            row.into_iter().collect()
        })
        .collect();
    let cursor_line = content.cursor.point.line.0 + display_offset;
    let cursor_line = (cursor_line >= 0 && cursor_line < backend.size.lines as i32)
        .then_some(cursor_line as usize);
    (lines, cursor_line)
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

/// 返回本机字符界面生成 ANSI 时使用的主题。
///
/// 适用场景：theme mutex 被 poisoned 时回退。示例：lock error -> dark。
fn terminal_tui_theme_mode(theme_mode: &Arc<Mutex<ThemeMode>>) -> ThemeMode {
    theme_mode
        .lock()
        .map(|mode| *mode)
        .unwrap_or(ThemeMode::Dark)
}

/// Detects Agent composer submit bytes sent through normal or kitty keyboard mode.
pub fn terminal_agent_input_submit_bytes(bytes: &[u8]) -> bool {
    bytes.contains(&b'\r')
        || bytes
            .windows(b"\x1b[13u".len())
            .any(|part| part == b"\x1b[13u")
}

/// Finds the Codex prompt row nearest to the active cursor line.
fn terminal_find_agent_prompt_line(lines: &[String], cursor_line: usize) -> Option<usize> {
    let lower_bound = cursor_line.saturating_sub(32);
    (lower_bound..=cursor_line).rev().find(|index| {
        lines
            .get(*index)
            .is_some_and(|line| terminal_line_has_agent_prompt(line))
    })
}

/// Detects the first visible composer line rendered by Codex.
fn terminal_line_has_agent_prompt(line: &str) -> bool {
    line.chars()
        .take(4)
        .find(|ch| !ch.is_whitespace())
        .is_some_and(|ch| matches!(ch, '›' | '!'))
}

/// Returns whether the prompt belongs to a non-composer Codex transient view.
fn terminal_prompt_belongs_to_transient_view(lines: &[String], prompt_line: usize) -> bool {
    let before_start = prompt_line.saturating_sub(8);
    lines[before_start..=prompt_line]
        .iter()
        .any(|line| terminal_line_is_codex_transient_view_marker(line))
        || lines
            .iter()
            .skip(prompt_line.saturating_add(1))
            .take(8)
            .any(|line| terminal_line_is_codex_transient_view_marker(line))
}

/// Detects Codex modal/list views that also render a selected row with `›`.
fn terminal_line_is_codex_transient_view_marker(line: &str) -> bool {
    let text = line.trim();
    text == "Press enter to continue"
        || text.contains("Update available!")
        || text.contains("Skip until next version")
        || text.contains("Update now")
}

/// Finds an http/https URL token and returns its span.
pub fn url_match_at_column(
    line: &str,
    column: usize,
    visible_line: i32,
) -> Option<TerminalUrlMatch> {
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

/// Finds a `path:line` or `path:start-end` token and returns its span.
pub fn file_line_match_at_column(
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

/// 从一行 terminal 纯文本中识别文件行或裸路径。
///
/// 适用场景：egui 与 TUI 共用相同语法。示例：点击 `./README.md` -> 路径匹配。
pub fn terminal_output_match_at_column(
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
pub fn resolve_terminal_file_path_from_roots(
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
pub fn terminal_output_search_roots(workspace: &TerminalWorkspaceMetadata) -> Vec<PathBuf> {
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

/// Returns the visual width for a terminal cell.
pub fn cell_width(cell: &Cell, base_width: f32) -> f32 {
    if cell.flags.contains(Flags::WIDE_CHAR) {
        base_width * 2.0
    } else {
        base_width
    }
}

/// Resolves foreground and background for a terminal cell.
pub fn terminal_cell_colors(
    cell: &Cell,
    selected: bool,
    colors: &alacritty_terminal::term::color::Colors,
    mode: ThemeMode,
) -> (Rgba, Rgba) {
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

/// Resolves alacritty ANSI colors to the current gsdv palette.
fn terminal_ansi_color(
    color: Color,
    _flags: Flags,
    _colors: &alacritty_terminal::term::color::Colors,
    mode: ThemeMode,
) -> Rgba {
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
fn rgb_color(rgb: Rgb) -> Rgba {
    Rgba::from_rgb(rgb.r, rgb.g, rgb.b)
}

/// Resolves named terminal colors from the gsdv theme.
fn named_terminal_color(named: NamedColor, mode: ThemeMode) -> Rgba {
    match named {
        NamedColor::Foreground | NamedColor::BrightForeground => palette::terminal_text_for(mode),
        NamedColor::Background => palette::bg_for(mode),
        NamedColor::Cursor => palette::terminal_text_for(mode),
        NamedColor::Black => palette::bg_for(mode),
        NamedColor::Red | NamedColor::BrightRed | NamedColor::DimRed => palette::danger_for(mode),
        NamedColor::Green | NamedColor::BrightGreen | NamedColor::DimGreen => {
            palette::success_for(mode)
        }
        NamedColor::Yellow | NamedColor::BrightYellow | NamedColor::DimYellow => {
            palette::warning_for(mode)
        }
        NamedColor::Blue | NamedColor::BrightBlue | NamedColor::DimBlue => {
            palette::primary_for(mode)
        }
        NamedColor::White | NamedColor::DimWhite => palette::terminal_white_for(mode),
        NamedColor::BrightWhite => palette::terminal_bright_white_for(mode),
        NamedColor::BrightBlack | NamedColor::DimBlack | NamedColor::DimForeground => {
            palette::muted_for(mode)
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
fn indexed_terminal_color(index: u8, mode: ThemeMode) -> Rgba {
    if let Some(color) = terminal_color(index as usize, mode) {
        return color;
    }
    match index {
        16..=231 => {
            let value = index - 16;
            let r = xterm_color_component(value / 36);
            let g = xterm_color_component((value / 6) % 6);
            let b = xterm_color_component(value % 6);
            Rgba::from_rgb(r, g, b)
        }
        232..=255 => {
            let value = 8 + (index - 232) * 10;
            Rgba::from_gray(value)
        }
        _ => palette::terminal_text_for(mode),
    }
}

/// Converts one xterm 6x6x6 color cube component.
fn xterm_color_component(value: u8) -> u8 {
    if value == 0 { 0 } else { 55 + value * 40 }
}

/// 返回当前主题的 terminal magenta。
fn terminal_magenta_for(mode: ThemeMode) -> Rgba {
    match mode {
        ThemeMode::Light | ThemeMode::Dark => Rgba::from_rgb(0xAA, 0x75, 0x9F),
    }
}

/// 返回兼容既有主题的 bright magenta。
fn terminal_bright_magenta_for(mode: ThemeMode) -> Rgba {
    match mode {
        ThemeMode::Light | ThemeMode::Dark => Rgba::from_rgb(0xC2, 0x8C, 0xB8),
    }
}

/// 返回兼容既有主题的 dim magenta。
fn terminal_dim_magenta_for(mode: ThemeMode) -> Rgba {
    match mode {
        ThemeMode::Light | ThemeMode::Dark => Rgba::from_rgb(0x70, 0x4D, 0x68),
    }
}

/// 返回当前主题的 terminal cyan。
fn terminal_cyan_for(mode: ThemeMode) -> Rgba {
    match mode {
        ThemeMode::Light | ThemeMode::Dark => Rgba::from_rgb(0x75, 0xB5, 0xAA),
    }
}

/// 返回兼容既有主题的 bright cyan。
fn terminal_bright_cyan_for(mode: ThemeMode) -> Rgba {
    match mode {
        ThemeMode::Light | ThemeMode::Dark => Rgba::from_rgb(0x93, 0xD3, 0xC3),
    }
}

/// 返回兼容既有主题的 dim cyan。
fn terminal_dim_cyan_for(mode: ThemeMode) -> Rgba {
    match mode {
        ThemeMode::Light | ThemeMode::Dark => Rgba::from_rgb(0x4D, 0x77, 0x70),
    }
}

/// Detect when the interactive CLI has entered character mode, e.g. Codex disables canonical input and echo.
#[cfg(unix)]
pub fn node_tty_ready(file: &std::fs::File) -> bool {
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

    event_tx: UnboundedSender<(u64, PtySignal)>,
    settings: BackendSettings,
    env: HashMap<String, String>,
) -> Result<TerminalBackend> {
    TerminalBackend::new(id, event_tx, settings, env)
}

pub fn command_display(shell: &str, args: &[String]) -> String {
    std::iter::once(shell)
        .chain(args.iter().map(String::as_str))
        .map(crate::shell::shell_quote)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The exit status of a child ended by a signal (SIGKILL, SIGSEGV, …): alacritty has no exit
/// code for it and sends only `Exit`.
const KILLED_BY_SIGNAL: i32 = -1;

/// The words for an exit status, e.g. 1 -> "exit code 1"; [`KILLED_BY_SIGNAL`] -> "killed by a
/// signal".
fn exit_status_label(code: i32) -> String {
    if code == KILLED_BY_SIGNAL {
        return "killed by a signal".to_owned();
    }
    format!("exit code {code}")
}

pub fn terminal_query_rgb(
    index: usize,
    colors: &terminal_color_table::Colors,
    mode: ThemeMode,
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

fn terminal_color(index: usize, mode: ThemeMode) -> Option<Rgba> {
    match index {
        TERMINAL_FOREGROUND_COLOR_INDEX => Some(palette::terminal_text_for(mode)),
        TERMINAL_BACKGROUND_COLOR_INDEX => Some(palette::bg_for(mode)),
        TERMINAL_CURSOR_COLOR_INDEX => Some(palette::terminal_text_for(mode)),
        0 => Some(palette::bg_for(mode)),
        1 | 9 => Some(palette::danger_for(mode)),
        2 | 10 => Some(palette::success_for(mode)),
        3 | 11 => Some(palette::warning_for(mode)),
        4 | 12 => Some(palette::primary_for(mode)),
        5 | 13 => Some(terminal_magenta_for(mode)),
        6 | 14 => Some(terminal_cyan_for(mode)),
        7 => Some(palette::terminal_white_for(mode)),
        8 => Some(palette::muted_for(mode)),
        15 => Some(palette::terminal_bright_white_for(mode)),
        _ => None,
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
        crate::perf_log::count("tui.update");
        crate::perf_log::add("tui.update.rows_reused", reused);
        crate::perf_log::add("tui.update.rows_encoded", encoded);
        crate::perf_log::duration_us("tui.update.encode_us", started.elapsed());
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
        let task = crate::task::spawn_on(&runtime, async move {
            while output_rx.changed().await.is_ok() {
                notify();
            }
        });
        TerminalTuiOutputWatch(task.abort_handle())
    }
}
impl TerminalBackend {
    /// 创建 PTY-backed terminal 并启动 alacritty reader 线程。
    fn new(
        id: u64,

        event_tx: UnboundedSender<(u64, PtySignal)>,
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
        let child_pid = pty.child().id();
        // Read before anything can reap the child: a pid alone may be reused later.
        #[cfg(unix)]
        let child = crate::process_ancestry::identify(child_pid);
        #[cfg(unix)]
        let startup_tty = settings
            .check_input_mode
            .then(|| pty.file().try_clone().map(Arc::new))
            .transpose()?;
        let repaint_enabled = Arc::new(AtomicBool::new(false));
        let wake = settings.wake;
        let pty = StatusPty::new(pty, id, event_tx.clone(), settings.agent);
        let proxy = TerminalEventProxy::new(
            id,
            event_tx,
            wake.clone(),
            repaint_enabled.clone(),
            settings.remote_output_tx,
            settings.tui_output_tx,
        );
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
        let pty_thread = event_loop.spawn();
        // Off Unix the thread is detached: alacritty hangs up the child when it ends.
        #[cfg(not(unix))]
        drop((pty_thread, settings.runtime));

        Ok(Self {
            #[cfg(unix)]
            startup_tty,
            #[cfg(unix)]
            child_stop: Some((pty_thread, settings.runtime)),
            #[cfg(unix)]
            child_pid,
            #[cfg(unix)]
            child,
            id,
            term,
            notifier,
            size,
            runtime_size,
            repaint_enabled,
            wake,
        })
    }

    /// 仅在终端 surface 可见时启用 repaint 唤醒。
    fn set_repaint_enabled(&self, enabled: bool) {
        self.repaint_enabled.store(enabled, Ordering::Relaxed);
    }

    /// 通过 alacritty notifier 向子进程写入字节。
    pub fn write_bytes(&self, bytes: Vec<u8>) {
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

    /// Make sure the child ends, on host drop or a user stop. The PTY reader ends with it, not
    /// before: a child cannot exit while its output is unread ([`crate::pty_reaper`]).
    ///
    /// Example: a child that ignores SIGHUP -> its group gets SIGKILL 2 s later; a second call
    /// does nothing.
    fn shutdown(&mut self) {
        // What it still prints is nothing to draw.
        self.set_repaint_enabled(false);
        #[cfg(not(unix))]
        let _ = self.notifier.0.send(Msg::Shutdown);
        #[cfg(unix)]
        if let Some((reader, runtime)) = self.child_stop.take() {
            crate::pty_reaper::reap(&runtime, self.child_pid, reader);
        }
    }

    /// 应用已经计算好的 terminal 尺寸。
    pub fn apply_resize(&mut self, next: TerminalSize) {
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

    /// Scrolls the terminal display or sends alternate-screen cursor keys.
    pub fn scroll(&mut self, delta: i32) {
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

        let kind = if delta > 0 {
            MouseEventKind::ScrollUp
        } else {
            MouseEventKind::ScrollDown
        };
        // Mouse-aware TUIs can scope scrolling to the pane below the pointer.
        // Old Web clients omit coordinates, so keep the historical center fallback.
        // The Web client sends one-based cells; the encoder takes zero-based ones.
        let (cols, lines) = (self.size.cols.max(1), self.size.lines.max(1));
        let (column, row) = pointer_cell
            .map(|(col, line)| (col.clamp(1, cols) - 1, line.clamp(1, lines) - 1))
            .unwrap_or_else(|| (cols.div_ceil(2) - 1, lines.div_ceil(2) - 1));
        let modes = termframe::input::MouseModes::from_term_mode(mode);
        let Some(report) =
            termframe::input::encode_mouse(kind, KeyModifiers::empty(), column, row, modes)
        else {
            return;
        };
        self.write_bytes(report.repeat(delta.unsigned_abs() as usize));
    }

    /// 把本机 TUI 的一个鼠标事件按子程序请求的模式编码进 PTY（0 基格子，越界夹到最后一列 / 行）。
    ///
    /// 适用场景：Helix 主键定位与拖选、横向滚轮。示例：SGR 下 (4, 0) 左键按下 -> `ESC[<0;5;1M`，
    /// 松开 -> `ESC[<0;5;1m`；Shift+横向右滚在 (5, 2) -> `ESC[<71;6;3M`；
    /// 子程序没开鼠标上报、或只开 1000 时拖动 -> 不发。
    fn send_tui_mouse(
        &mut self,
        kind: MouseEventKind,
        modifiers: KeyModifiers,
        column: u16,
        row: u16,
    ) {
        // 触发条件：crossterm 给出零基字符坐标，编码器同样收零基坐标。
        // 防止回归：点击越过 PTY grid 时夹到最后一列 / 行。
        let column = column.min(self.size.cols.saturating_sub(1));
        let row = row.min(self.size.lines.saturating_sub(1));
        let modes = termframe::input::MouseModes::from_term_mode(*self.term.lock().mode());
        // 模式没开、只开 1000 时的拖动、传统格式坐标放不下：编码器返回 None，不发。
        if let Some(report) = termframe::input::encode_mouse(kind, modifiers, column, row, modes) {
            self.write_bytes(report);
        }
    }
}
impl AlacrittyTermSize {
    /// Creates emulator dimensions from visible columns and rows.
    pub fn new(cols: usize, lines: usize) -> Self {
        Self { cols, lines }
    }
}
impl WorkspaceTerminalHost {
    pub fn spawn(
        wake: TerminalWake,
        workspace: &TerminalWorkspaceMetadata,
        kind: TerminalSurfaceKind,
        agent_launch: &AgentLaunchConfig,
        network_settings: &NetworkSettings,

        theme_mode: ThemeMode,
        runtime_handle: Handle,
        event_sink: TerminalRuntimeEventSink,
    ) -> Result<Self> {
        Self::spawn_with_agent_session(
            wake,
            workspace,
            kind,
            agent_launch,
            network_settings,
            theme_mode,
            runtime_handle,
            event_sink,
            workspace.session_id.as_deref(),
            None,
        )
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
        self.bind_session(workspace.agent_kind, workspace.session_id.as_deref());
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
        TerminalSessionSource::new(
            self.session_metadata.clone(),
            self.remote_output_tx.subscribe(),
        )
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

    /// 在同进程 TUI 中滚动 terminal，不要求 WebSocket session 所有权。
    ///
    /// 适用场景：`gsdv tui` 鼠标滚轮。`pointer_cell` 是 TUI 给的 0 基格子（Web 路径是 1 基）。
    /// 例：delta=3 -> 向上滚三行；鼠标模式下 cell (5, 2) -> 三个 `ESC[<64;6;3M`。
    pub fn scroll_direct(&mut self, delta: i32, pointer_cell: Option<(u16, u16)>) {
        // backend 的滚轮坐标沿用 Web 客户端的 1 基约定；直接传 0 基会把报告报到左上一格。
        let pointer_cell =
            pointer_cell.map(|(col, row)| (col.saturating_add(1), row.saturating_add(1)));
        self.backend.scroll_remote(delta, pointer_cell);
        if self.tui_output_tx.receiver_count() > 0 {
            self.tui_output_tx
                .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
        }
    }

    /// 在同进程 TUI 中把一个鼠标事件原样交给开着鼠标上报的子程序（0 基格子），不要求 WebSocket 所有权。
    ///
    /// 适用场景：Helix 主键点击 / 拖选、横向滚轮（终端没有横向回滚，只有子程序能用）。
    /// 示例：`ScrollRight, SHIFT, 5, 2` -> SGR `ESC[<71;6;3M`；子程序没开鼠标上报 -> 不发。
    pub fn send_tui_mouse_direct(
        &mut self,
        kind: MouseEventKind,
        modifiers: KeyModifiers,
        column: u16,
        row: u16,
    ) {
        self.backend.send_tui_mouse(kind, modifiers, column, row);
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

    pub fn launched_with_resume(&self) -> bool {
        self.launched_with_resume
    }

    /// Pid of the program this terminal started, e.g. the Agent CLI; None off Unix.
    ///
    /// Example: a host running `claude` as pid 4242 -> Some(4242).
    pub fn child_pid(&self) -> Option<u32> {
        #[cfg(unix)]
        return Some(self.backend.child_pid);
        #[cfg(not(unix))]
        return None;
    }

    /// The program this terminal started, with its start time; None off Unix or when it was
    /// gone right after its start. Example: m1's codex -> Some({4242, started}).
    pub fn child_process(&self) -> Option<crate::process_ancestry::ProcId> {
        #[cfg(unix)]
        return self.backend.child;
        #[cfg(not(unix))]
        return None;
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
    pub fn set_runtime_theme_mode(&self, theme_mode: ThemeMode) {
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

    /// Whether the NMK CLI reads keys itself yet: it left canonical mode, so input written now
    /// is not flushed when it does. Hosts without that check are always ready.
    /// Example: Codex still loading -> false; Codex composer drawn -> true; a shell -> true.
    pub fn input_ready(&mut self) -> bool {
        #[cfg(unix)]
        if let Some(file) = &self.backend.startup_tty {
            if !node_tty_ready(file) {
                return false;
            }
            self.backend.startup_tty = None;
        }
        true
    }

    /// Whether the program takes a paste as one piece, which a CLI switches on for its prompt.
    /// Example: Claude at its prompt -> true; one still loading -> false.
    pub fn bracketed_paste(&self) -> bool {
        self.terminal_mode().contains(TermMode::BRACKETED_PASTE)
    }

    /// The text on the screen without white space, so a line the program wrapped is whole.
    /// Example: "› Read this" / "  first" -> "›Readthisfirst".
    pub fn visible_solid_text(&self) -> String {
        let (lines, _) = terminal_visible_text_snapshot(&self.backend);
        lines
            .iter()
            .flat_map(|line| line.chars())
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    pub fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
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

    /// 提交当前 terminal 应用里的输入草稿。
    pub fn submit_current_input(&mut self) {
        crate::perf_log::count("terminal.submit_current_input");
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

    /// Points the Web session stream at the provider session this terminal now runs; a change
    /// wakes subscribed streams so they switch files without waiting for PTY output.
    ///
    /// Example: an NMK node registers session "s1" -> its stream opens s1's JSONL; same id -> no-op.
    pub fn bind_session(&mut self, agent_kind: AgentKind, session_id: Option<&str>) {
        let mut metadata = self
            .session_metadata
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if metadata.agent_kind == agent_kind && metadata.session_id.as_deref() == session_id {
            return;
        }
        metadata.agent_kind = agent_kind;
        metadata.session_id = session_id.map(str::to_owned);
        drop(metadata);
        // Session rollover may arrive from a Hook before the PTY emits more bytes.
        if self.remote_output_tx.receiver_count() > 0 {
            self.remote_output_tx
                .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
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
        self.backend.write_bytes(bytes.to_vec());
    }

    /// 返回当前子进程声明的 terminal 输入模式。
    pub fn terminal_mode(&self) -> TermMode {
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

    /// The last non-empty visible line of the terminal, e.g. the error a CLI printed before
    /// it exited: "account/read failed: workspace routing discovery timed out (code -32603)".
    pub fn last_output_line(&self) -> Option<String> {
        let (lines, _) = terminal_visible_text_snapshot(&self.backend);
        lines
            .into_iter()
            .rev()
            .map(|line| line.trim().to_owned())
            .find(|line| !line.is_empty())
    }

    /// What the agent in it does by its own reports, e.g. Codex in a turn -> Busy; an exited
    /// process -> Unknown.
    pub fn activity(&self) -> WorkspaceActivity {
        self.runtime_state
            .lock()
            .map_or(WorkspaceActivity::Unknown, |state| state.activity)
    }

    /// Whether the agent waits for, or works beside, something it started below itself, e.g.
    /// Claude after its answer with a background command still running -> true.
    pub fn children_working(&self) -> bool {
        self.runtime_state
            .lock()
            .is_ok_and(|state| state.children_working)
    }
}

impl WorkspaceTerminalHost {
    /// 关闭 workspace 时放弃 shell 历史，Drop 不再写回 sidecar。
    ///
    /// 适用场景：workspace 已关闭、历史 sidecar 已删除。例：关闭 `/repo` -> 不留 `terminal.txt`。
    pub fn discard_history(&mut self) {
        self.persist_history = false;
    }

    pub fn take_abnormal_agent_exit(&mut self) -> Option<AgentProcessExit> {
        self.runtime_state
            .lock()
            .ok()
            .and_then(|mut state| state.abnormal_exit.take())
    }
}
