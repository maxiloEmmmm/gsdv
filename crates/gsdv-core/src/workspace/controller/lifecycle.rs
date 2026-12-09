use super::*;
pub const SCREENSHOT_REQUEST_FILE: &str = "capture.request";

pub const WORKSPACE_RAIL_WIDTH: f32 = 152.0;

pub const COMPACT_WORKSPACE_RAIL_WIDTH: f32 = 36.0;

/// Outline 折叠后与 Agent col 相同的恢复条宽度。
pub const COLLAPSED_OUTLINE_WIDTH: f32 = 28.0;

pub const RAIL_EDGE_INSET: f32 = 2.0;

pub const BOTTOM_BAR_HEIGHT: f32 = 22.0;

pub const AGENT_THEME_RESTART_DELAY: Duration = Duration::from_millis(900);

pub const SCREENSHOT_REQUEST_POLL_INTERVAL: Duration = Duration::from_millis(250);

pub const FS_WATCH_DEBOUNCE: Duration = Duration::from_millis(250);

pub const EXTRA_TOOLS_SCAN_INTERVAL: Duration = Duration::from_secs(5);

pub const WORKSPACE_STORE_SAVE_DEBOUNCE: Duration = Duration::from_millis(120);

pub const WORKSPACE_STORE_RETRY_DELAY: Duration = Duration::from_secs(2);

pub const AGENT_BUSY_AUTO_GO_INPUT: &[u8] = b"go\r";

pub const AGENT_QUICK_REPLIES: [&str; 9] = [
    "ok",
    "next",
    "go",
    "hi?",
    "showMeCode",
    "showMeFiles-Lines",
    "WDYT?",
    "markItDone",
    "markItDoneAndNext",
];

pub const MARKDOWN_OUTLINE_WIDTH_FRACTION: f32 = 0.20;

pub const MARKDOWN_OUTLINE_SCROLL_TOP_PADDING: f32 = 48.0;

pub const RECENT_MARKDOWN_LIMIT: usize = 200;

pub const MARKDOWN_DIFF_HISTORY_LIMIT: usize = 2000;

pub const MARKDOWN_NAME_SUGGESTIONS: &[&str] = &["AGENTS.md", "README.md", "PLAN.md", "TODO.md"];

pub const APP_NAME: &str = "gsdv";

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const APP_COPYRIGHT: &str = "Copyright 2026 gsdv contributors.";

pub const APP_DESCRIPTION: &str =
    "Single-process egui workspace for Markdown projects, embedded agents, and terminal surfaces.";

pub const POMODORO_MEOW_INTERVAL: Duration = Duration::from_millis(1450);

pub const POMODORO_ANIMATION_FRAME: Duration = Duration::from_millis(33);

pub const POMODORO_RETURN_TO_WORK_DURATION: Duration = Duration::from_millis(3_000);

pub const POMODORO_RETURN_QUESTION_RAMP: Duration = Duration::from_millis(1_200);

pub const POMODORO_RETURN_QUESTION_COUNT: usize = 5;

pub const POMODORO_REST_QUIET_DURATION: Duration = Duration::from_secs(10);

pub const POMODORO_REST_QUIET_QUESTION_COUNT: usize = 5;

pub const POMODORO_PEEK_ORBIT_TEXT: &str = "差不多到时间咯";

pub const POMODORO_GRAVITY_LENS_RADIUS: f32 = 260.0;

/// AppEvent 唯一队列的发送端。

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MarkdownOutlinePanelResult {
    /// Requested scroll target from a heading click.
    pub scroll_target: Option<f32>,
    /// Whether the collapse button was clicked.
    pub collapse_outline: bool,
}

pub struct FsWatchDirtyState {
    /// Workspaces whose outline should be rebuilt after debounce.
    pub outline_workspaces: BTreeSet<usize>,
    /// Workspaces whose workflow tree should be rebuilt after debounce.
    pub workflow_workspaces: BTreeSet<usize>,
    /// First workspace event timestamp used for debounce.
    pub outline_dirty_at: Option<Instant>,
}

pub struct FsWatcherService {
    /// 所有被观察 app 路径共享的 notify watcher。
    pub watcher: Option<notify::RecommendedWatcher>,
    /// notify callback 使用的唯一 AppEvent 队列。
    pub event_tx: AppEventSender,
    /// watcher callback 用来唤醒 UI 的可选 egui context。
    pub repaint_ctx: Arc<Mutex<Option<FrontendWake>>>,
    /// watcher callback 唤醒 UI 时使用的 FPS 控制器。

    /// Workspace roots used only for event routing.
    pub workspace_roots: Vec<PathBuf>,
    /// Actual workspace directories registered with notify.
    pub watched_workspace_dirs: BTreeSet<PathBuf>,
    /// Per-workspace opened directories used to route external outline roots.
    pub workspace_watch_specs: Vec<WorkspaceWatchSpec>,
    /// 最近一次 watcher 配置错误。
    pub last_error: Option<String>,
}

/// Filesystem watch scope for one workspace.
///
/// Example: root `/repo` plus opened `src` -> both are watched non-recursively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceWatchSpec {
    /// Workspace root used to route repository-local events.
    pub root: PathBuf,
    /// Directories that are currently opened by visible UI state.
    pub opened_dirs: BTreeSet<PathBuf>,
}

/// Normalizes one workspace watch spec and drops ignored or missing directories.
///
/// Example: `target` under a workspace -> excluded before notify sees it.
pub fn normalize_workspace_watch_spec(spec: &WorkspaceWatchSpec) -> WorkspaceWatchSpec {
    let root = canonical_watch_path(&spec.root);
    let opened_dirs = spec
        .opened_dirs
        .iter()
        .map(|path| canonical_watch_path(path))
        .filter(|path| path.is_dir())
        .filter(|path| {
            // 触发条件：workspace root 很大且含 target/node_modules。
            // 不能交给 notify recursive: 它没有业务 ignore 规则。
            // 防止回归：隐藏目录重新占用大量 inotify watch 内存。
            path == &root || !should_skip_workspace_watch_path(&root, path)
        })
        .collect::<BTreeSet<_>>();
    WorkspaceWatchSpec { root, opened_dirs }
}

/// 注册与匹配用的真实路径：macOS FSEvents 总是上报解析过符号链接的路径（`/tmp` ->
/// `/private/tmp`、`/var` -> `/private/var`、软链接进来的项目目录），workspace 路径不解析就
/// 永远匹配不上，外部改动不会刷新 outline / 预览。解析失败（目录已不存在）时退回原路径。
pub fn canonical_watch_path(path: &Path) -> PathBuf {
    let path = comparable_watch_path(path);
    std::fs::canonicalize(&path).unwrap_or(path)
}

/// Returns whether a filesystem event belongs to one workspace watch scope.
///
/// Example: attached opened dir event -> routes to the owning workspace.
pub fn workspace_watch_spec_matches(spec: &WorkspaceWatchSpec, path: &Path) -> bool {
    path == spec.root
        || path.starts_with(&spec.root)
        || spec
            .opened_dirs
            .iter()
            .any(|dir| path == dir || path.starts_with(dir))
}

/// Returns whether a notify path can affect the visible Markdown outline.
///
/// Example: `README.md` content change -> `true`; `target/app.o` change -> `false`.
pub fn path_is_outline_refresh_path(root: &Path, path: &Path, kind: EventKind) -> bool {
    if path == root {
        return true;
    }
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
    {
        return true;
    }
    // 触发条件：notify 上报目录级结构变化，路径可能没有扩展名。
    // 不能只看 .md：目录新增/删除/重命名会改变可展开节点。
    // 防止回归：新建目录后 outline 不显示，或删除目录后残留。
    matches!(
        kind,
        EventKind::Create(CreateKind::Folder | CreateKind::Any | CreateKind::Other)
            | EventKind::Remove(RemoveKind::Folder | RemoveKind::Any | RemoveKind::Other)
            | EventKind::Modify(ModifyKind::Name(_))
            | EventKind::Any
            | EventKind::Other
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsWatchAppEvent {
    /// A workspace file tree changed.
    WorkspaceChanged {
        /// Workspace index affected by the event.
        index: usize,
        /// Whether the changed path can affect the Markdown outline tree.
        outline: bool,
        /// Whether the changed path is under the workflow spec directory.
        workflow: bool,
    },
    /// Watcher setup or runtime error.
    WatcherError(String),
}

/// 记录存在的定时唤醒候选，适用于定位 UI 空转来源。
pub fn count_next_update_candidate(label: &'static str, duration: Option<Duration>) {
    if duration.is_some() {
        crate::perf_log::count(label);
    }
}

impl FsWatchDirtyState {
    /// Creates dirty state.
    pub fn new() -> Self {
        Self {
            outline_workspaces: BTreeSet::new(),
            workflow_workspaces: BTreeSet::new(),
            outline_dirty_at: None,
        }
    }

    /// Marks one workspace outline dirty from a filesystem event.
    pub fn mark_outline_dirty(&mut self, index: usize) {
        self.outline_workspaces.insert(index);
        self.outline_dirty_at = Some(Instant::now());
    }

    /// Marks one workspace workflow tree dirty from a spec file event.
    pub fn mark_workflow_dirty(&mut self, index: usize) {
        self.workflow_workspaces.insert(index);
        self.outline_dirty_at = Some(Instant::now());
    }

    /// Drops the closed workspace and shifts later indexes left.
    ///
    /// Example: dirty `{0, 2}` and closing 1 -> `{0, 1}`; closing 0 -> `{1}`.
    pub fn forget_closed_workspace(&mut self, closed: usize) {
        let shift = |set: &BTreeSet<usize>| -> BTreeSet<usize> {
            set.iter()
                .filter_map(|&index| index_after_close(index, closed))
                .collect()
        };
        self.outline_workspaces = shift(&self.outline_workspaces);
        self.workflow_workspaces = shift(&self.workflow_workspaces);
        if self.outline_workspaces.is_empty() && self.workflow_workspaces.is_empty() {
            self.outline_dirty_at = None;
        }
    }

    /// Keeps workspace dirty indexes valid after workspace list changes.
    pub fn clamp_workspace_indexes(&mut self, len: usize) {
        self.outline_workspaces.retain(|index| *index < len);
        self.workflow_workspaces.retain(|index| *index < len);
        if self.outline_workspaces.is_empty() && self.workflow_workspaces.is_empty() {
            self.outline_dirty_at = None;
        }
    }
}

impl FsWatcherService {
    /// 创建 app 级全局文件系统 watcher。
    pub fn new(event_tx: AppEventSender) -> Self {
        let repaint_ctx = Arc::new(Mutex::new(None));
        let mut service = Self {
            watcher: None,
            event_tx,
            repaint_ctx,

            workspace_roots: Vec::new(),
            watched_workspace_dirs: BTreeSet::new(),
            workspace_watch_specs: Vec::new(),
            last_error: None,
        };
        service.ensure_watcher();
        service
    }

    /// Stores the egui context used by watcher callbacks to wake the app.
    pub fn set_repaint_context(&mut self, ctx: FrontendWake) {
        if let Ok(mut repaint_ctx) = self.repaint_ctx.lock() {
            *repaint_ctx = Some(ctx);
        }
    }

    /// Creates the notify watcher once and keeps future registrations on it.
    pub fn ensure_watcher(&mut self) {
        if self.watcher.is_some() {
            return;
        }
        let event_tx = self.event_tx.clone();
        let repaint_ctx = self.repaint_ctx.clone();

        match notify::recommended_watcher(move |event| {
            let _ = event_tx.send(AppEvent::FsWatch(event));
            if let Ok(repaint_ctx) = repaint_ctx.lock()
                && let Some(ctx) = repaint_ctx.as_ref()
            {
                ctx.request_repaint();
            }
        }) {
            Ok(watcher) => {
                self.watcher = Some(watcher);
                self.last_error = None;
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
            }
        }
    }

    /// Registers currently opened workspace directories on the shared watcher.
    ///
    /// Example: collapsed `target` dir -> no watch is registered for it.
    pub fn sync_workspace_watches(&mut self, specs: &[WorkspaceWatchSpec]) {
        let next_specs = specs
            .iter()
            .map(normalize_workspace_watch_spec)
            .collect::<Vec<_>>();
        let next_roots = next_specs
            .iter()
            .map(|spec| spec.root.clone())
            .collect::<Vec<_>>();
        let next_dirs = next_specs
            .iter()
            .flat_map(|spec| spec.opened_dirs.iter().cloned())
            .collect::<BTreeSet<_>>();
        if self.workspace_roots == next_roots && self.watched_workspace_dirs == next_dirs {
            return;
        }

        for path in self.watched_workspace_dirs.clone() {
            if !next_dirs.contains(&path) {
                self.unwatch_path(&path);
            }
        }
        for path in &next_dirs {
            if !self.watched_workspace_dirs.contains(path) {
                // A requirement may be added to a collapsed project or a new
                // project directory. Watch the spec tree without walking the rest
                // of the repository or its build outputs.
                let mode = if path.ends_with(crate::workflow::GSDV_SPEC_DIR) {
                    RecursiveMode::Recursive
                } else {
                    RecursiveMode::NonRecursive
                };
                self.watch_path(path, mode);
            }
        }

        self.workspace_roots = next_roots;
        self.watched_workspace_dirs = next_dirs;
        self.workspace_watch_specs = next_specs;
    }

    /// 将单个 notify 事件映射到受影响的 app 资源。
    pub fn map_notify_event(&self, event: notify::Event, events: &mut Vec<FsWatchAppEvent>) {
        let mut workspace_indexes = BTreeMap::new();
        let mut workflow_indexes = BTreeSet::new();
        for path in event.paths {
            let path = comparable_watch_path(&path);
            for (index, spec) in self.workspace_watch_specs.iter().enumerate() {
                if workspace_watch_spec_matches(spec, &path) {
                    if path != spec.root && should_skip_workspace_watch_path(&spec.root, &path) {
                        continue;
                    }
                    let outline = path_is_outline_refresh_path(&spec.root, &path, event.kind);
                    workspace_indexes
                        .entry(index)
                        .and_modify(|existing| *existing |= outline)
                        .or_insert(outline);
                    if path_is_workflow_spec_path(&spec.root, &path) {
                        workflow_indexes.insert(index);
                    }
                }
            }
        }
        for (index, outline) in workspace_indexes {
            events.push(FsWatchAppEvent::WorkspaceChanged {
                index,
                outline,
                workflow: workflow_indexes.contains(&index),
            });
        }
    }

    /// Registers one path and records setup errors without panicking.
    pub fn watch_path(&mut self, path: &Path, recursive_mode: RecursiveMode) -> bool {
        self.ensure_watcher();
        let Some(watcher) = self.watcher.as_mut() else {
            return false;
        };
        match watcher.watch(path, recursive_mode) {
            Ok(()) => {
                self.last_error = None;
                true
            }
            Err(error) => {
                self.last_error = Some(format!("{}: {error}", path.display()));
                false
            }
        }
    }

    /// Removes one path from the shared watcher.
    pub fn unwatch_path(&mut self, path: &Path) {
        if let Some(watcher) = self.watcher.as_mut() {
            let _ = watcher.unwatch(path);
        }
    }
}

/// Shared lifecycle operations for a workspace event loop.
pub trait LifecycleActions: WorkspaceHost {
    fn current_workspace(&self) -> Option<&WorkspaceViewData> {
        self.workspace.workspaces.get(self.active_workspace())
    }
    fn current_workspace_mut(&mut self) -> Option<&mut WorkspaceViewData> {
        let active_index = self.router.current().workspace_index;
        self.workspace.workspaces.get_mut(active_index)
    }
    /// Returns the configured lower bound between application-driven frames.
    fn max_repaint_interval(&self) -> Duration {
        max_frame_rate_interval(self.runtime_settings.max_frame_rate)
    }
    /// 请求一次完整 UI repaint，适用于可见状态已经变脏的场景。
    fn request_app_repaint(&mut self) {
        crate::perf_log::count("app.request_repaint");
        self.mark_render_dirty();
    }
    /// 通过无参 FPS 闸门请求一次 egui 唤醒。
    fn request_repaint(&self) {
        crate::perf_log::count("app.request_repaint_gate");
        let Some(ctx) = self.app_repaint_ctx.as_ref() else {
            crate::perf_log::count("app.request_repaint_no_ctx");
            return;
        };
        self.wake(ctx).request_repaint();
    }
    /// 标记完整 UI frame 已变脏，并调度下一次允许的 repaint。
    fn mark_render_dirty(&mut self) {
        crate::perf_log::count("app.mark_render_dirty");
        self.render_dirty = true;
        if !self.rendering_frame {
            self.schedule_dirty_render();
        }
    }
    /// 唤醒 UI，让 FPS 闸门决定具体 repaint 时间。
    fn schedule_dirty_render(&self) {
        crate::perf_log::count("app.schedule_dirty_render");
        self.request_repaint();
    }
    /// 最近一个业务截止时间（store debounce、fs watch、watchdog、toast、番茄钟等）。
    ///
    /// GUI 与 TUI 共用：到点后由 `enqueue_update_events` 把到期项转成 AppEvent。
    fn next_update_delay(&self) -> Option<Duration> {
        let mut next = self.screenshot_request_poll_enabled.then(|| {
            crate::perf_log::count("app.next_update.screenshot_poll");
            duration_until_due(
                self.last_screenshot_request_poll,
                SCREENSHOT_REQUEST_POLL_INTERVAL,
            )
        });
        let fs_watch = self.next_fs_watch_dirty_delay();
        count_next_update_candidate("app.next_update.fs_watch", fs_watch);
        next = min_optional_duration(next, fs_watch);
        let workspace_store = self.next_workspace_store_save_delay();
        count_next_update_candidate("app.next_update.workspace_store", workspace_store);
        next = min_optional_duration(next, workspace_store);
        let busy_watchdog = self.next_agent_busy_watchdog_delay();
        count_next_update_candidate("app.next_update.busy_watchdog", busy_watchdog);
        next = min_optional_duration(next, busy_watchdog);
        let theme_restart = self.next_pending_agent_theme_restart_delay();
        count_next_update_candidate("app.next_update.theme_restart", theme_restart);
        next = min_optional_duration(next, theme_restart);
        let live_panel = self.next_live_panel_tick_delay();
        count_next_update_candidate("app.next_update.live_panel", live_panel);
        next = min_optional_duration(next, live_panel);
        let toast = self.next_toast_expiration_delay();
        count_next_update_candidate("app.next_update.toast", toast);
        next = min_optional_duration(next, toast);
        let pomodoro_state = self.next_pomodoro_state_delay();
        count_next_update_candidate("app.next_update.pomodoro_state", pomodoro_state);
        next = min_optional_duration(next, pomodoro_state);
        let pomodoro = self.next_pomodoro_delay();
        count_next_update_candidate("app.next_update.pomodoro", pomodoro);
        next = min_optional_duration(next, pomodoro);
        let extra_tools = self.next_extra_tools_delay();
        count_next_update_candidate("app.next_update.extra_tools", extra_tools);
        min_optional_duration(next, extra_tools)
    }
    /// 判断番茄钟状态机是否需要进入事件队列。
    fn pomodoro_state_event_due(&self) -> bool {
        self.desired_pomodoro_overlay() != self.current_pomodoro_overlay()
            || self
                .next_pomodoro_state_delay()
                .is_some_and(|delay| delay.is_zero())
    }
    /// 返回番茄钟状态机的最近截止时间，不包含纯动画帧。
    fn next_pomodoro_state_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.pomodoro.phase_started_at);
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                Some(pomodoro_work_duration(&self.runtime_settings).saturating_sub(elapsed))
            }
            PomodoroPhase::WaitingForRestQuiet => {
                Some(POMODORO_REST_QUIET_DURATION.saturating_sub(elapsed))
            }
            PomodoroPhase::Resting => {
                Some(pomodoro_rest_duration(&self.runtime_settings).saturating_sub(elapsed))
            }
            PomodoroPhase::ReadyToWork => None,
            PomodoroPhase::ReturningToWork => {
                Some(POMODORO_RETURN_TO_WORK_DURATION.saturating_sub(elapsed))
            }
        }
    }
    /// 返回番茄钟计时器或动画需要的最近唤醒时间。
    fn next_pomodoro_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        let now = Instant::now();
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                let total = pomodoro_work_duration(&self.runtime_settings);
                let elapsed = now.duration_since(self.pomodoro.phase_started_at);
                let peek_at = total.mul_f32(pomodoro_warning_progress(&self.runtime_settings));
                if elapsed >= peek_at {
                    Some(POMODORO_ANIMATION_FRAME)
                } else {
                    Some(peek_at.saturating_sub(elapsed))
                }
            }
            PomodoroPhase::WaitingForRestQuiet
            | PomodoroPhase::Resting
            | PomodoroPhase::ReadyToWork
            | PomodoroPhase::ReturningToWork => Some(POMODORO_ANIMATION_FRAME),
        }
    }
    /// 返回 Busy Agent 无输出自动继续的最近唤醒时间。
    fn next_agent_busy_watchdog_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        let delay = agent_busy_auto_go_delay(&self.runtime_settings);
        self.workspace
            .workspaces
            .iter()
            .enumerate()
            .flat_map(|(index, workspace)| {
                agent_slots_for_workspace(workspace)
                    .into_iter()
                    .filter_map(move |slot| {
                        if self.agent_slot_activity(index, &slot) != WorkspaceActivity::Busy {
                            return None;
                        }
                        self.agent_busy_watchdogs
                            .get(index)
                            .and_then(|states| states.get(&slot))
                            .and_then(|state| state.next_due_delay(now, delay))
                    })
            })
            .min()
    }
    /// 返回 workspace store writer 的最近合并保存时间。
    fn next_workspace_store_save_delay(&self) -> Option<Duration> {
        self.workspace.workspace_store_dirty_at.map(|dirty_at| {
            let save_at = dirty_at + WORKSPACE_STORE_SAVE_DEBOUNCE;
            save_at
                .max(self.workspace_store_retry_at.unwrap_or(save_at))
                .saturating_duration_since(Instant::now())
        })
    }
    /// 返回主题变化触发的 Agent 延迟重启最近时间。
    fn next_pending_agent_theme_restart_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        self.pending_agent_theme_restarts
            .iter()
            .filter_map(|pending| pending.map(|deadline| deadline.saturating_duration_since(now)))
            .min()
    }
    /// 安排最早提示的过期唤醒，例如两条提示剩余 1 秒、3 秒时返回 1 秒。
    fn next_toast_expiration_delay(&self) -> Option<Duration> {
        // 每个 Toast 的寿命相同，按打开顺序遍历时首项即最早到期。
        let (_, first) = self.toasts().next()?;
        Some(notifications::TOAST_LIFETIME.saturating_sub(first.created_at.elapsed()))
    }
    /// 查找活动工作区的终端抽屉，例如切换到无抽屉的工作区 -> false。
    fn workspace_terminal_drawer_is_open(&self) -> bool {
        self.layer(LayerKind::Terminal).is_some()
    }
    /// 查找活动工作区的 Helix 抽屉，例如打开 diff 的文件 -> true。
    fn helix_drawer_is_open(&self) -> bool {
        self.layer(LayerKind::Helix).is_some()
    }
}
impl<H: WorkspaceHost> LifecycleActions for H {}
