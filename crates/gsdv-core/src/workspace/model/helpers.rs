use crate::agent::AgentKind;
use crate::data::{self, *};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use std::{env, process::Command};
/// 判断 workspace watcher 是否应该忽略这个路径。
///
/// 触发条件：notify 上报构建产物或缓存目录里的改动。
/// 不能只在 outline 层过滤：watcher 仍会制造无意义刷新事件。
/// 防止回归：dist/.nx 等目录频繁变化时不会打断当前 UI 状态。
pub fn should_skip_workspace_watch_path(workspace_root: &Path, path: &Path) -> bool {
    let relative = path.strip_prefix(workspace_root).unwrap_or(path);
    relative.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        WORKSPACE_WATCH_IGNORED_DIRS.contains(&name.as_ref())
    })
}

pub fn document_open_mode(current: CenterMode) -> CenterMode {
    match current {
        CenterMode::Preview => CenterMode::Preview,
        _ => CenterMode::Editor,
    }
}

/// Returns whether optional screenshot request file polling is enabled.
pub fn screenshot_request_poll_enabled() -> bool {
    env::var_os(SCREENSHOT_REQUEST_POLL_ENV)
        .and_then(|value| value.into_string().ok())
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "on"))
}

/// Normalizes paths for watcher registration and event matching.
pub fn comparable_watch_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

/// Returns the minimum interval enforced between app-scheduled frames.
pub fn max_frame_rate_interval(max_frame_rate: u16) -> Duration {
    let max_frame_rate = max_frame_rate.clamp(data::MIN_MAX_FRAME_RATE, data::MAX_MAX_FRAME_RATE);
    Duration::from_secs_f64(1.0 / f64::from(max_frame_rate))
}

/// 返回 Busy Agent 无输出自动继续的等待时间。
pub fn agent_busy_auto_go_delay(settings: &RuntimeSettings) -> Duration {
    let minutes = settings.agent_busy_auto_go_minutes.clamp(
        data::MIN_AGENT_BUSY_AUTO_GO_MINUTES,
        data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
    );
    Duration::from_secs(u64::from(minutes) * 60)
}

/// Returns how long remains before a periodic task is due.
pub fn duration_until_due(last: Instant, interval: Duration) -> Duration {
    interval.saturating_sub(last.elapsed())
}

/// Returns the earliest available duration while allowing absent timers.
pub fn min_optional_duration(left: Option<Duration>, right: Option<Duration>) -> Option<Duration> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(left), None) => Some(left),
        (None, Some(right)) => Some(right),
        (None, None) => None,
    }
}

pub fn display_path(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

pub fn resolve_workspace_path(workspace_root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace_root.join(path)
    }
}

/// 在系统文件管理器中定位路径，适用于 outline 和终端路径点击。
pub fn reveal_path_command(absolute: &Path) -> Result<(), String> {
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(absolute).status()
    } else if cfg!(target_os = "windows") {
        Command::new("explorer")
            .arg("/select,")
            .arg(absolute)
            .status()
    } else {
        // 触发条件：Linux 文件管理器没有统一的 reveal-file 参数。
        // 不能对目录也打开 parent：目录点击要直接定位到该目录。
        // 防止回归：终端目录路径点击只打开上级目录。
        let target = if absolute.is_dir() {
            absolute
        } else {
            absolute.parent().unwrap_or(absolute)
        };
        Command::new("xdg-open").arg(target).status()
    };
    result.map(|_| ()).map_err(|error| error.to_string())
}

/// 返回配置里的工作时长。
pub fn pomodoro_work_duration(settings: &RuntimeSettings) -> Duration {
    Duration::from_secs(u64::from(settings.pomodoro_work_minutes.max(1)) * 60)
}

/// 返回配置里的休息时长。
pub fn pomodoro_rest_duration(settings: &RuntimeSettings) -> Duration {
    Duration::from_secs(u64::from(settings.pomodoro_rest_minutes.max(1)) * 60)
}

/// 返回顶部计时条使用的工作完成进度。
pub fn pomodoro_work_progress(settings: &RuntimeSettings, started_at: Instant) -> f32 {
    let total = pomodoro_work_duration(settings).as_secs_f32().max(1.0);
    (Instant::now().duration_since(started_at).as_secs_f32() / total).clamp(0.0, 1.0)
}

/// 返回哈基米开始预警时的工作进度。
pub fn pomodoro_warning_progress(settings: &RuntimeSettings) -> f32 {
    let remaining = settings.pomodoro_warning_remaining_percent.clamp(
        data::MIN_POMODORO_WARNING_REMAINING_PERCENT,
        data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
    );
    1.0 - f32::from(remaining) / 100.0
}

/// 等图表的调试截图最多等多久（之后照常截，图表还在准备也截）。
pub const DEBUG_CAPTURE_SETTLE_TIMEOUT: Duration = Duration::from_secs(8);
pub const SCREENSHOT_REQUEST_POLL_ENV: &str = "GSDV_SCREENSHOT_REQUEST_POLL";

pub const WORKSPACE_WATCH_IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".jj",
    ".gsdv",
    ".idea",
    ".vscode",
    ".direnv",
    ".cache",
    ".pnpm-store",
    ".yarn",
    ".npm",
    ".next",
    ".nx",
    ".nuxt",
    ".svelte-kit",
    ".parcel-cache",
    ".turbo",
    ".terraform",
    ".terraform.d",
    ".serverless",
    ".aws-sam",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".venv",
    "venv",
    "vendor",
    "dist",
    "build",
    "coverage",
    "target",
    "node_modules",
];

/// Builds the app-owned async runtime for non-render work.
pub fn build_background_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("gsdv-bg")
        .build()
        .expect("background runtime must start")
}

/// 返回无显式配置时使用的 agent 类型。
pub fn default_agent_kind_from_available_commands() -> AgentKind {
    if !command_exists(AgentKind::Codex.command()) && command_exists(AgentKind::Claude.command()) {
        AgentKind::Claude
    } else {
        AgentKind::Codex
    }
}

/// 判断命令名是否能在当前 PATH 中解析到普通文件。
pub fn command_exists(command: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(command).is_file())
}
