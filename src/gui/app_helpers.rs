//! App 子模块共享的轻量 helper。
//!
//! 这里放路径、截图、脚本、快捷键和小型 UI 控件 helper。它们不拥有
//! app 状态，也不能直接触发后台工作。

use super::*;
use crate::gui::repaint_gate;
use egui_antd as ant;
use std::thread;

/// 判断 workspace watcher 是否应该忽略这个路径。
///
/// 触发条件：notify 上报构建产物或缓存目录里的改动。
/// 不能只在 outline 层过滤：watcher 仍会制造无意义刷新事件。
/// 防止回归：dist/.nx 等目录频繁变化时不会打断当前 UI 状态。
pub(super) fn should_skip_workspace_watch_path(workspace_root: &Path, path: &Path) -> bool {
    let relative = path.strip_prefix(workspace_root).unwrap_or(path);
    relative.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        WORKSPACE_WATCH_IGNORED_DIRS.contains(&name.as_ref())
    })
}

pub(super) fn text_event_matches(event: &egui::Event, value: &str) -> bool {
    matches!(event, egui::Event::Text(text) if text == value)
}

/// Extracts IME commits that still need manual text insertion.
pub(super) fn markdown_editor_ime_commit_texts_from_events(events: &[egui::Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => {
                Some(text.clone())
            }
            _ => None,
        })
        .filter(|commit| !events.iter().any(|event| text_event_matches(event, commit)))
        .collect()
}

/// 将 TextEdit 的 IME 区域稳定到当前光标附近。
pub(super) fn stabilize_text_edit_ime_output(
    ui: &Ui,
    output: &TextEditOutput,
    font_id: &egui::FontId,
) {
    if !output.response.has_focus() {
        return;
    }
    let Some(cursor_range) = output.cursor_range else {
        return;
    };
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(font_id));
    let cursor_rect = egui::text_selection::text_cursor_state::cursor_rect(
        &output.galley,
        &cursor_range.primary,
        row_height,
    )
    .translate(output.galley_pos.to_vec2());
    let to_global = ui
        .ctx()
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or_default();
    let cursor_rect = to_global * cursor_rect;
    // 触发条件：egui-winit 0.31 将 IMEOutput.rect 传给系统候选窗。
    // 不能使用 TextEdit 默认整块编辑区：大文档滚动时候选窗会远离光标。
    // 防止回归：中文输入法候选栏漂移或偶尔不出现。
    ui.ctx().output_mut(|platform_output| {
        platform_output.ime = Some(egui::output::IMEOutput {
            purpose: egui::IMEPurpose::Normal,
            rect: cursor_rect,
            cursor_rect,
            should_interrupt_composition: false,
        });
    });
}

/// 构建 Codex OAuth token 请求客户端，适用于 Settings 里的代理配置。
pub(super) fn codex_auth_client(settings: &NetworkSettings) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder();
    let proxy = settings.proxy.trim();
    if settings.proxy_enabled && !proxy.is_empty() {
        let no_proxy = reqwest::NoProxy::from_string(&settings.effective_no_proxy());
        let proxy = reqwest::Proxy::all(proxy)
            .map_err(|error| format!("invalid Codex auth proxy: {error}"))?
            .no_proxy(no_proxy);
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|error| format!("failed to build Codex auth HTTP client: {error}"))
}

/// 与各类抽屉共用 Foreground，实例在同一层内按栈排序。例如确认框打开后位于工作流之上。
pub(super) fn modal_dialog_order() -> egui::Order {
    egui::Order::Foreground
}

pub(super) fn theme_mode_label(mode: theme::ThemeMode) -> &'static str {
    match mode {
        theme::ThemeMode::Light => "light",
        theme::ThemeMode::Dark => "dark",
    }
}

pub(super) fn document_open_mode(current: CenterMode) -> CenterMode {
    match current {
        CenterMode::Preview => CenterMode::Preview,
        _ => CenterMode::Editor,
    }
}

/// Converts the reviewer terminal-style minimum width into UI pixels.
pub(super) fn reviewer_min_width_px() -> f32 {
    f32::from(crate::reviewer::MIN_REVIEWER_WIDTH) * 8.5
}

pub(super) use uiloop::egui::keep_focus;

/// Returns whether optional screenshot request file polling is enabled.
pub(super) fn screenshot_request_poll_enabled() -> bool {
    env::var_os(SCREENSHOT_REQUEST_POLL_ENV)
        .and_then(|value| value.into_string().ok())
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "on"))
}

/// Normalizes paths for watcher registration and event matching.
pub(super) fn comparable_watch_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

/// Finds an existing path suitable for registering a filesystem watcher.
pub(super) fn nearest_existing_watch_path(path: &Path) -> PathBuf {
    let mut candidate = comparable_watch_path(path);
    loop {
        if candidate.exists() {
            return candidate;
        }
        if !candidate.pop() {
            return PathBuf::from(".");
        }
    }
}

/// Returns the minimum interval enforced between app-scheduled frames.
pub(super) fn max_frame_rate_interval(max_frame_rate: u16) -> Duration {
    let max_frame_rate = max_frame_rate.clamp(data::MIN_MAX_FRAME_RATE, data::MAX_MAX_FRAME_RATE);
    Duration::from_secs_f64(1.0 / f64::from(max_frame_rate))
}

/// 返回 Busy Agent 无输出自动继续的等待时间。
pub(super) fn agent_busy_auto_go_delay(settings: &RuntimeSettings) -> Duration {
    let minutes = settings.agent_busy_auto_go_minutes.clamp(
        data::MIN_AGENT_BUSY_AUTO_GO_MINUTES,
        data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
    );
    Duration::from_secs(u64::from(minutes) * 60)
}

/// Returns custom Agent quick replies as trimmed non-empty lines.
pub(super) fn agent_custom_quick_reply_lines(value: &str) -> Vec<&str> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// Returns how long remains before a periodic task is due.
pub(super) fn duration_until_due(last: Instant, interval: Duration) -> Duration {
    interval.saturating_sub(last.elapsed())
}

/// Returns the earliest available duration while allowing absent timers.
pub(super) fn min_optional_duration(
    left: Option<Duration>,
    right: Option<Duration>,
) -> Option<Duration> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(left), None) => Some(left),
        (None, Some(right)) => Some(right),
        (None, None) => None,
    }
}

/// 在右下角提示栈绘制 Message，例如保存成功显示勾选图标。
pub(super) fn toast_card(ui: &mut Ui, toast: &Toast) {
    ui.set_max_width(304.0_f32.min(ui.available_width()));
    ant::message_card(ui, theme::toast_status(toast.color), &toast.message);
}

/// 显示终端后端错误，点击 Retry 时返回 true。
pub(super) fn terminal_error_panel(
    ui: &mut Ui,
    title: &'static str,
    message: &str,
    hint: &'static str,
    language: AppLanguage,
) -> bool {
    let message = if message == "No backend error was reported." {
        i18n::text(language, "No backend error was reported.")
    } else {
        message
    };
    let detail = format!("{message}\n{}", i18n::text(language, hint));
    ant::alert_with(
        ui,
        i18n::text(language, title),
        Some(&detail),
        ant::AlertOptions {
            status: ant::Status::Error,
            show_icon: true,
            ..Default::default()
        },
        |ui| secondary_action(ui, i18n::text(language, "Retry")).clicked(),
    )
    .inner
}

/// Rebuilds branch dialog visibility when the user edits the filter.
pub(super) fn filtered_branch_indices(branches: &[BranchInfo], filter: &str) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    branches
        .iter()
        .enumerate()
        .filter_map(|(index, branch)| {
            (needle.is_empty() || branch.label.to_lowercase().contains(&needle)).then_some(index)
        })
        .collect()
}

pub(super) fn display_path(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

pub(super) fn workspace_title_path(workspace: &WorkspaceViewData, path: &Path) -> String {
    path.strip_prefix(&workspace.path)
        .ok()
        .map(display_path)
        .unwrap_or_else(|| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| display_path(path))
        })
}

pub(super) fn truncate_middle(value: &str, max_chars: usize) -> String {
    let char_count = value.chars().count();
    if char_count <= max_chars || max_chars < 8 {
        return value.to_string();
    }
    let left_count = (max_chars - 3) / 2;
    let right_count = max_chars - 3 - left_count;
    let left: String = value.chars().take(left_count).collect();
    let right: String = value
        .chars()
        .rev()
        .take(right_count)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{left}...{right}")
}

pub(super) fn resolve_workspace_path(workspace_root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace_root.join(path)
    }
}

/// 在系统文件管理器中定位路径，适用于 outline 和终端路径点击。
pub(super) fn reveal_path_command(absolute: &Path) -> Result<(), String> {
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

pub(super) fn load_reviewer_scripts() -> io::Result<Vec<ReviewerScript>> {
    let Some(dir) = reviewer_script_dir() else {
        return Ok(Vec::new());
    };
    load_reviewer_scripts_from_dir(&dir)
}

pub(super) fn load_reviewer_scripts_from_dir(dir: &Path) -> io::Result<Vec<ReviewerScript>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let mut scripts = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("sh") {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let tip = reviewer_script_tip(&path)?;
        scripts.push(ReviewerScript {
            label: file_name.to_string(),
            path,
            tip,
        });
    }
    scripts.sort_by(|left, right| left.label.cmp(&right.label));
    Ok(scripts)
}

pub(super) fn reviewer_script_requires_confirm(script: &ReviewerScript) -> bool {
    script.label.ends_with("-confirm.sh")
}

pub(super) fn reviewer_script_tip(path: &Path) -> io::Result<Option<String>> {
    let file = fs::File::open(path)?;
    let mut lines = BufReader::new(file).lines();
    let _ = lines.next();
    let Some(line) = lines.next().transpose()? else {
        return Ok(None);
    };
    let Some(tip) = line.strip_prefix("#tip:") else {
        return Ok(None);
    };
    let tip = tip.trim();
    if tip.is_empty() {
        Ok(None)
    } else {
        Ok(Some(tip.to_string()))
    }
}

pub(super) fn reviewer_script_dir() -> Option<PathBuf> {
    env::var_os("GSDV_REVIEWER_SCRIPT_DIR")
        .map(PathBuf::from)
        .or_else(|| crate::home::home_dir().map(|home| home.join(".gsdv/reviewer")))
}

pub(super) fn run_reviewer_script_process(
    tx: AppEventSender,
    repaint_ctx: Option<egui::Context>,
    repaint_controller: repaint_gate::RepaintController,
    script_label: String,
    script_path: PathBuf,
    target_label: String,
    target_root: PathBuf,
    project_dir: PathBuf,
    repo_name: String,
    network_settings: NetworkSettings,
) {
    let mut command = Command::new("sh");
    if let Some(gws) = data::ensure_workspace_store_dir(&project_dir) {
        command.env("GWS", gws);
    }
    let spawn_result = command
        .arg(&script_path)
        .arg(&target_root)
        .arg(&project_dir)
        .arg(&target_label)
        .current_dir(&target_root)
        .envs(network_settings.env_vars())
        .env("GSDV_REVIEWER_SCRIPT", &script_path)
        .env("GSDV_REVIEWER_PROJECT_DIR", &project_dir)
        .env("GSDV_REVIEWER_REPO_ROOT", &target_root)
        .env("GSDV_REVIEWER_REPO_LABEL", &target_label)
        .env("GSDV_REVIEWER_REPO", &repo_name)
        .env("GSDV_WORKSPACE_DIR", &project_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();

    let mut child = match spawn_result {
        Ok(child) => child,
        Err(error) => {
            send_notification(
                &tx,
                repaint_ctx.as_ref(),
                &repaint_controller,
                format!("[script] failed to start {script_label} for {target_label}: {error}"),
            );
            return;
        }
    };

    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn_script_pipe_reader(
            stdout,
            "stdout",
            tx.clone(),
            repaint_ctx.clone(),
            repaint_controller.clone(),
        ));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn_script_pipe_reader(
            stderr,
            "stderr",
            tx.clone(),
            repaint_ctx.clone(),
            repaint_controller.clone(),
        ));
    }

    let wait_result = child.wait();
    for reader in readers {
        let _ = reader.join();
    }

    match wait_result {
        Ok(status) => {
            let exit = status
                .code()
                .map(|code| format!("code {code}"))
                .unwrap_or_else(|| status.to_string());
            send_notification(
                &tx,
                repaint_ctx.as_ref(),
                &repaint_controller,
                format!("[exit] {script_label} for {target_label}: {exit}"),
            );
        }
        Err(error) => send_notification(
            &tx,
            repaint_ctx.as_ref(),
            &repaint_controller,
            format!("[exit] {script_label} for {target_label}: wait failed: {error}"),
        ),
    }
}

pub(super) fn reviewer_script_reason_line(
    script_label: &str,
    target_label: &str,
    target_root: &Path,
) -> String {
    format!(
        "[script] because reviewer repo action was requested for {target_label}, running {script_label} in {}",
        target_root.display()
    )
}

pub(super) fn spawn_script_pipe_reader<R>(
    reader: R,
    stream: &'static str,
    tx: AppEventSender,
    repaint_ctx: Option<egui::Context>,
    repaint_controller: repaint_gate::RepaintController,
) -> thread::JoinHandle<()>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(_) => {
                    trim_line_ending(&mut bytes);
                    let text = String::from_utf8_lossy(&bytes);
                    send_notification(
                        &tx,
                        repaint_ctx.as_ref(),
                        &repaint_controller,
                        format!("[{stream}] {text}"),
                    );
                }
                Err(error) => {
                    send_notification(
                        &tx,
                        repaint_ctx.as_ref(),
                        &repaint_controller,
                        format!("[{stream}] read failed: {error}"),
                    );
                    break;
                }
            }
        }
    })
}

pub(super) fn trim_line_ending(bytes: &mut Vec<u8>) {
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
}

/// 投递 reviewer script 输出，并唤醒通知抽屉刷新。
pub(super) fn send_notification(
    tx: &AppEventSender,
    repaint_ctx: Option<&egui::Context>,
    repaint_controller: &repaint_gate::RepaintController,
    line: String,
) {
    if tx.send(AppEvent::Notification(line)).is_ok()
        && let Some(ctx) = repaint_ctx
    {
        repaint_controller.request_repaint(ctx);
    }
}

pub(super) fn screenshot_dir() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("target")
        .join("gsdv-screenshots")
}

pub(super) fn screenshot_request_path() -> PathBuf {
    screenshot_dir().join(SCREENSHOT_REQUEST_FILE)
}

pub(super) fn screenshot_latest_path() -> PathBuf {
    screenshot_dir().join("latest.txt")
}

pub(super) fn save_color_image_png(
    path: &Path,
    color_image: &egui::ColorImage,
) -> Result<(), String> {
    let mut rgba = Vec::with_capacity(color_image.pixels.len() * 4);
    for pixel in &color_image.pixels {
        rgba.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b(), pixel.a()]);
    }
    save_rgba_image_png(
        path,
        color_image.size[0] as u32,
        color_image.size[1] as u32,
        &rgba,
    )
}

pub(super) fn save_rgba_image_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    image::save_buffer(path, rgba, width, height, image::ColorType::Rgba8)
        .map_err(|error| error.to_string())
}

pub(super) fn section_label(text: &str) -> RichText {
    RichText::new(text)
        .strong()
        .size(11.0)
        .color(theme::muted())
}

pub(super) fn muted(text: &str) -> RichText {
    RichText::new(text).color(theme::muted())
}

/// 绘制对话框主操作，例如 Save。
pub(super) fn primary_action(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(ant::Button::primary(text))
}

/// 绘制通用次要操作，例如 Cancel。
pub(super) fn secondary_action(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(ant::Button::new(text))
}

/// 在文件名输入框旁显示建议，例如 README.md。
pub(super) fn markdown_name_suggestion_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(ant::Button::new(text).size(ant::Size::Small))
}

/// 查找内置图标，例如 coffee 对应休息按钮。
fn outlined_icon(name: &str) -> ant::OfficialIcon {
    ant::OfficialIcon::find(name, ant::IconStyle::Outlined).expect("bundled Ant Design action icon")
}

/// 绘制帮助入口，悬停时显示打开快捷键帮助的说明。
pub(super) fn help_entry_button(ui: &mut Ui, language: AppLanguage) -> egui::Response {
    let button = ant::Button::new(i18n::text(language, "Help"))
        .variant(ant::ButtonVariant::Text)
        .size(ant::Size::Small)
        .icon(outlined_icon("question-circle"), ant::IconPlacement::Start);
    ant::tooltip(ui.add(button), i18n::text(language, "Open keyboard help"))
}

/// 绘制手动休息入口，例如设置禁用时展示对应原因。
pub(super) fn rest_entry_button(
    ui: &mut Ui,
    enabled: bool,
    language: AppLanguage,
) -> egui::Response {
    let button = ant::Button::new(i18n::text(language, "Rest"))
        .variant(ant::ButtonVariant::Text)
        .enabled(enabled)
        .size(ant::Size::Small)
        .icon(outlined_icon("coffee"), ant::IconPlacement::Start);
    let hint = if enabled {
        "Start rest now"
    } else {
        "Pomodoro is disabled in settings"
    };
    ant::tooltip(ui.add(button), i18n::text(language, hint))
}

/// 绘制手动工作入口，例如计时中显示 Reset。
pub(super) fn work_entry_button(
    ui: &mut Ui,
    enabled: bool,
    reset: bool,
    language: AppLanguage,
) -> egui::Response {
    let (label, icon, hint) = if reset {
        ("Reset", "reload", "Reset work timer")
    } else {
        ("Work", "play-circle", "Start work now")
    };
    let button = ant::Button::new(i18n::text(language, label))
        .variant(ant::ButtonVariant::Text)
        .size(ant::Size::Small)
        .enabled(enabled)
        .icon(outlined_icon(icon), ant::IconPlacement::Start);
    let hint = if enabled {
        hint
    } else {
        "Pomodoro is disabled in settings"
    };
    ant::tooltip(ui.add(button), i18n::text(language, hint))
}

/// 返回配置里的工作时长。
pub(super) fn pomodoro_work_duration(settings: &RuntimeSettings) -> Duration {
    Duration::from_secs(u64::from(settings.pomodoro_work_minutes.max(1)) * 60)
}

/// 返回配置里的休息时长。
pub(super) fn pomodoro_rest_duration(settings: &RuntimeSettings) -> Duration {
    Duration::from_secs(u64::from(settings.pomodoro_rest_minutes.max(1)) * 60)
}

/// 返回休息哈基米标签需要显示的剩余时间。
pub(super) fn pomodoro_rest_remaining(
    settings: &RuntimeSettings,
    state: &PomodoroState,
    now: Instant,
) -> Duration {
    pomodoro_rest_duration(settings).saturating_sub(now.duration_since(state.phase_started_at))
}

/// 把时长格式化成紧凑计时标签。
pub(super) fn format_minutes_seconds(duration: Duration) -> String {
    let total_seconds = duration.as_secs();
    format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60)
}

/// 返回顶部计时条使用的工作完成进度。
pub(super) fn pomodoro_work_progress(settings: &RuntimeSettings, state: &PomodoroState) -> f32 {
    let total = pomodoro_work_duration(settings).as_secs_f32().max(1.0);
    (Instant::now()
        .duration_since(state.phase_started_at)
        .as_secs_f32()
        / total)
        .clamp(0.0, 1.0)
}

/// 返回哈基米开始预警时的工作进度。
pub(super) fn pomodoro_warning_progress(settings: &RuntimeSettings) -> f32 {
    let remaining = settings.pomodoro_warning_remaining_percent.clamp(
        data::MIN_POMODORO_WARNING_REMAINING_PERCENT,
        data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
    );
    1.0 - f32::from(remaining) / 100.0
}

/// 检测能让哈基米离开待工作状态的用户输入。
pub(super) fn pomodoro_ready_input_detected(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::PointerMoved(_)
                | egui::Event::PointerButton { pressed: true, .. }
                | egui::Event::Key { pressed: true, .. }
        )
    })
}

/// 解码内置哈基米图片。
pub(super) fn hajimi_color_image() -> Option<egui::ColorImage> {
    let image = image::load_from_memory(include_bytes!("../../assets/hajimi.png")).ok()?;
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

/// 绘制带轻微状态动画的哈基米。
pub(super) fn draw_hajimi_cat(
    ui: &mut Ui,
    rect: Rect,
    texture: &egui::TextureHandle,
    phase: PomodoroPhase,
    phase_elapsed: Duration,
) {
    let painter = ui.painter();
    let t = phase_elapsed.as_secs_f32();
    let bounce = (t * 8.0).sin() * 3.0;
    let sway = (t * 3.2).sin() * 4.0;
    let scale = 1.0 + (t * 5.4).sin() * 0.012;
    let animated = Rect::from_center_size(rect.center(), rect.size() * scale);
    let base = animated.translate(Vec2::new(sway, bounce));
    painter.image(
        texture.id(),
        base,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    match phase {
        PomodoroPhase::WaitingForRestQuiet => {
            draw_pomodoro_rest_quiet_questions(painter, base, phase_elapsed);
        }
        PomodoroPhase::ReadyToWork => {
            painter.text(
                egui::pos2(base.center().x, base.top() - 8.0),
                Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(30.0),
                theme::warning(),
            );
        }
        PomodoroPhase::ReturningToWork => {
            draw_pomodoro_return_questions(painter, base, phase_elapsed);
        }
        PomodoroPhase::Working | PomodoroPhase::Resting => {}
    }
}

/// 绘制等待安静阶段的 5 个旋转问号。
pub(super) fn draw_pomodoro_rest_quiet_questions(
    painter: &egui::Painter,
    cat_rect: Rect,
    elapsed: Duration,
) {
    let positions = pomodoro_rest_quiet_question_positions(cat_rect, elapsed);
    let font = egui::FontId::proportional(26.0);
    for position in positions {
        painter.text(
            position,
            Align2::CENTER_CENTER,
            "?",
            font.clone(),
            theme::warning(),
        );
    }
}

/// 计算等待安静阶段的问号圆环位置。
pub(super) fn pomodoro_rest_quiet_question_positions(
    cat_rect: Rect,
    elapsed: Duration,
) -> Vec<egui::Pos2> {
    let center = egui::pos2(cat_rect.center().x, cat_rect.top() + 18.0);
    let base_angle = elapsed.as_secs_f32() * std::f32::consts::TAU * 0.9;
    let radius = 30.0;
    (0..POMODORO_REST_QUIET_QUESTION_COUNT)
        .map(|index| {
            let angle = base_angle
                + index as f32 / POMODORO_REST_QUIET_QUESTION_COUNT as f32 * std::f32::consts::TAU;
            center + Vec2::new(angle.cos() * radius, angle.sin() * radius)
        })
        .collect()
}

/// 绘制哈基米退出休息模式时的问号。
pub(super) fn draw_pomodoro_return_questions(
    painter: &egui::Painter,
    cat_rect: Rect,
    elapsed: Duration,
) {
    let positions = pomodoro_return_question_positions(cat_rect, elapsed);
    let font = egui::FontId::proportional(26.0);
    for position in positions {
        painter.text(
            position,
            Align2::CENTER_CENTER,
            "?",
            font.clone(),
            theme::warning(),
        );
    }
}

/// 计算休息转工作退场动画里的问号位置。
pub(super) fn pomodoro_return_question_positions(
    cat_rect: Rect,
    elapsed: Duration,
) -> Vec<egui::Pos2> {
    let count = pomodoro_return_question_count(elapsed);
    if count == 0 {
        return Vec::new();
    }
    let center = egui::pos2(cat_rect.center().x, cat_rect.top() + 18.0);
    if elapsed < POMODORO_RETURN_QUESTION_RAMP {
        return (0..count)
            .map(|index| {
                let offset = (index as f32 - (count.saturating_sub(1)) as f32 * 0.5) * 18.0;
                center + Vec2::new(offset, 0.0)
            })
            .collect();
    }
    let elapsed_after_ramp = elapsed.saturating_sub(POMODORO_RETURN_QUESTION_RAMP);
    let spin_progress = elapsed_after_ramp.as_secs_f32()
        / POMODORO_RETURN_TO_WORK_DURATION
            .saturating_sub(POMODORO_RETURN_QUESTION_RAMP)
            .as_secs_f32()
            .max(0.001);
    let base_angle = spin_progress * std::f32::consts::TAU * 2.0;
    let radius = 30.0;
    (0..POMODORO_RETURN_QUESTION_COUNT)
        .map(|index| {
            let angle = base_angle
                + index as f32 / POMODORO_RETURN_QUESTION_COUNT as f32 * std::f32::consts::TAU;
            center + Vec2::new(angle.cos() * radius, angle.sin() * radius)
        })
        .collect()
}

/// 返回退场动画当前可见的问号数量。
pub(super) fn pomodoro_return_question_count(elapsed: Duration) -> usize {
    if elapsed >= POMODORO_RETURN_QUESTION_RAMP {
        return POMODORO_RETURN_QUESTION_COUNT;
    }
    let progress = elapsed.as_secs_f32() / POMODORO_RETURN_QUESTION_RAMP.as_secs_f32().max(0.001);
    ((progress * POMODORO_RETURN_QUESTION_COUNT as f32).floor() as usize + 1)
        .min(POMODORO_RETURN_QUESTION_COUNT)
}

/// 按休息模式的身体动画绘制工作末段哈基米。
pub(super) fn draw_hajimi_work_warning_cat(
    ui: &mut Ui,
    rect: Rect,
    texture: &egui::TextureHandle,
    reveal: f32,
    elapsed: Duration,
) {
    let reveal = reveal.clamp(0.0, 1.0);
    let t = elapsed.as_secs_f32();
    let bounce = (t * 8.0).sin() * 3.0;
    let sway = (t * 3.2).sin() * 4.0;
    let scale = 1.0 + (t * 5.4).sin() * 0.012;
    let animated = Rect::from_center_size(rect.center(), rect.size() * scale);
    let base = animated.translate(Vec2::new(sway, bounce));
    let blur = (1.0 - reveal) * 14.0;
    let tint =
        Color32::from_rgba_unmultiplied(255, 255, 255, ((0.20 + reveal * 0.80) * 255.0) as u8);
    let offsets = [
        Vec2::new(-blur, 0.0),
        Vec2::new(blur, 0.0),
        Vec2::new(0.0, -blur),
        Vec2::new(0.0, blur),
    ];
    for offset in offsets {
        ui.painter().image(
            texture.id(),
            base.translate(offset),
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::from_rgba_unmultiplied(255, 255, 255, ((1.0 - reveal) * 72.0) as u8),
        );
    }
    ui.painter().image(
        texture.id(),
        base,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
    draw_pomodoro_peek_orbit_text(ui.painter(), base, elapsed);
}

/// 绘制工作末段围绕哈基米旋转的提示文字。
pub(super) fn draw_pomodoro_peek_orbit_text(
    painter: &egui::Painter,
    cat_rect: Rect,
    elapsed: Duration,
) {
    let font = egui::FontId::new(18.0, theme::editor_system_font_family());
    let color = Color32::from_rgb(0xD9, 0x77, 0x06);
    for (ch, pos) in pomodoro_peek_orbit_text_positions(cat_rect, elapsed) {
        painter.text(pos, Align2::CENTER_CENTER, ch, font.clone(), color);
    }
}

/// 计算围绕哈基米旋转的每个提示字位置。
pub(super) fn pomodoro_peek_orbit_text_positions(
    cat_rect: Rect,
    elapsed: Duration,
) -> Vec<(char, egui::Pos2)> {
    let chars = POMODORO_PEEK_ORBIT_TEXT.chars().collect::<Vec<_>>();
    if chars.is_empty() {
        return Vec::new();
    }
    let center = cat_rect.center() + Vec2::new(0.0, -8.0);
    let radius_x = cat_rect.width() * 0.52;
    let radius_y = cat_rect.height() * 0.45;
    let base_angle = elapsed.as_secs_f32() * 1.65;
    chars
        .iter()
        .enumerate()
        .map(|(index, ch)| {
            let angle = base_angle + index as f32 / chars.len() as f32 * std::f32::consts::TAU;
            let pos = center + Vec2::new(angle.cos() * radius_x, angle.sin() * radius_y);
            (*ch, pos)
        })
        .collect()
}

/// 在工作区侧栏显示添加按钮，例如中文使用加号图标和“添加”提示。
pub(super) fn subtle_icon_button(ui: &mut Ui, text: &str) -> egui::Response {
    let button =
        ant::Button::icon_only(text, outlined_icon("plus")).variant(ant::ButtonVariant::Text);
    ant::tooltip(ui.add(button), text)
}

/// 使用 Tag 显示状态，例如绿色的运行中标签。
pub(super) fn badge(ui: &mut Ui, text: &str, color: Color32) {
    ant::tag_presented(
        ui,
        text,
        ant::TagOptions::default(),
        ant::TagPresentation {
            color: Some(color),
            ..Default::default()
        },
    );
}

/// 显示单字符方形头像，例如工作区侧栏的 g 图标。
pub(super) fn pill_icon(ui: &mut Ui, text: &str, color: Color32) {
    ant::avatar_with(
        ui,
        ant::AvatarItem {
            label: text,
            background: Some(color),
            ..Default::default()
        },
        ant::AvatarOptions {
            shape: ant::AvatarShape::Square,
            ..Default::default()
        },
    );
}

#[cfg(test)]
pub(super) fn filtered_reviewer_rows(
    rows: &[crate::reviewer::app::GuiReviewerRow],
    filter: &str,
) -> Vec<(usize, crate::reviewer::app::GuiReviewerRow)> {
    let needle = filter.trim().to_lowercase();
    rows.iter()
        .cloned()
        .enumerate()
        .filter(|(_, row)| needle.is_empty() || row.label.to_lowercase().contains(&needle))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewerShortcutAction {
    Open,
    Exit,
}

pub(super) fn reviewer_shortcut_action(
    command: bool,
    alt: bool,
    r: bool,
    enter: bool,
    in_reviewer_route: bool,
) -> Option<ReviewerShortcutAction> {
    if (command || alt) && r {
        return Some(if in_reviewer_route {
            ReviewerShortcutAction::Exit
        } else {
            ReviewerShortcutAction::Open
        });
    }
    if command && enter {
        return Some(ReviewerShortcutAction::Open);
    }
    None
}

pub(super) fn help_shortcut_pressed(input: &egui::InputState) -> bool {
    let shortcut_modifier_down = command_or_alt_shortcut_modifier(input.modifiers);
    input
        .events
        .iter()
        .any(|event| help_shortcut_event_pressed(event, shortcut_modifier_down))
        || (input.key_pressed(egui::Key::Period)
            && command_or_alt_shortcut_modifier(input.modifiers))
}

pub(super) fn help_shortcut_action(command: bool, alt: bool, period: bool) -> bool {
    period && (command || alt)
}

pub(super) fn notification_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::K,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if command_or_alt_shortcut_modifier(*modifiers)
        ) || matches!(
            event,
            egui::Event::Key {
                physical_key: Some(egui::Key::K),
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if command_or_alt_shortcut_modifier(*modifiers)
        )
    }) || (input.key_pressed(egui::Key::K) && command_or_alt_shortcut_modifier(input.modifiers))
}

pub(super) fn editor_preview_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::E,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if command_or_alt_shortcut_modifier(*modifiers)
        ) || matches!(
            event,
            egui::Event::Key {
                physical_key: Some(egui::Key::E),
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if command_or_alt_shortcut_modifier(*modifiers)
        )
    }) || (input.key_pressed(egui::Key::E) && command_or_alt_shortcut_modifier(input.modifiers))
}

pub(super) fn tree_collapse_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::W,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.mac_cmd && !modifiers.ctrl && !modifiers.alt
        ) || matches!(
            event,
            egui::Event::Key {
                physical_key: Some(egui::Key::W),
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.mac_cmd && !modifiers.ctrl && !modifiers.alt
        )
    }) || (input.key_pressed(egui::Key::W)
        && !input.modifiers.command
        && !input.modifiers.mac_cmd
        && !input.modifiers.ctrl
        && !input.modifiers.alt)
}

pub(super) fn outline_favorite_filter_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::V,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.mac_cmd && !modifiers.ctrl && !modifiers.alt
        ) || matches!(
            event,
            egui::Event::Key {
                physical_key: Some(egui::Key::V),
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.mac_cmd && !modifiers.ctrl && !modifiers.alt
        )
    }) || (input.key_pressed(egui::Key::V)
        && !input.modifiers.command
        && !input.modifiers.mac_cmd
        && !input.modifiers.ctrl
        && !input.modifiers.alt)
}

/// Returns whether a text edit route should keep a shortcut from globals.
pub(super) fn text_edit_pre_global_shortcut_consumed(
    input: &egui::InputState,
    text_edit_focused: bool,
) -> bool {
    text_edit_focused
        && (text_edit_cut_shortcut_pressed(input)
            || text_edit_copy_shortcut_pressed(input)
            || text_edit_undo_shortcut_pressed(input))
}

/// Detects cut commands generated by platform text editing shortcuts.
pub(super) fn text_edit_cut_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| match event {
        egui::Event::Cut => true,
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => {
            (*key == egui::Key::X || *physical_key == Some(egui::Key::X))
                && text_edit_cut_modifiers(*modifiers)
        }
        _ => false,
    }) || (input.key_pressed(egui::Key::X) && text_edit_cut_modifiers(input.modifiers))
}

/// Checks cut modifiers while a text editor owns the focused route.
pub(super) fn text_edit_cut_modifiers(modifiers: egui::Modifiers) -> bool {
    modifiers.command || modifiers.mac_cmd || modifiers.ctrl
}

/// 检测文本编辑器内部的复制快捷键。
pub(super) fn text_edit_copy_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| match event {
        egui::Event::Copy => true,
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => {
            (*key == egui::Key::C || *physical_key == Some(egui::Key::C))
                && text_edit_copy_modifiers(*modifiers)
        }
        _ => false,
    }) || (input.key_pressed(egui::Key::C) && text_edit_copy_modifiers(input.modifiers))
}

/// 判断当前修饰键是否是文本复制快捷键组合。
pub(super) fn text_edit_copy_modifiers(modifiers: egui::Modifiers) -> bool {
    (modifiers.command || modifiers.mac_cmd || modifiers.ctrl) && !modifiers.alt && !modifiers.shift
}

/// 检测文本编辑器内部的撤销/重做快捷键。
pub(super) fn text_edit_undo_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| match event {
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => {
            (*key == egui::Key::Z || *physical_key == Some(egui::Key::Z))
                && text_edit_undo_modifiers(*modifiers)
        }
        _ => false,
    }) || (input.key_pressed(egui::Key::Z) && text_edit_undo_modifiers(input.modifiers))
}

/// 判断当前修饰键是否是文本撤销/重做快捷键组合。
pub(super) fn text_edit_undo_modifiers(modifiers: egui::Modifiers) -> bool {
    (modifiers.command || modifiers.mac_cmd || modifiers.ctrl) && !modifiers.alt
}

/// 截图调试命令里的输入（逻辑像素）：`pointer:x,y` 移动指针；`click:x,y` 单击，`double-click:x,y` 双击（同一帧里
/// 两次按下 / 松开），`right-click:x,y` 打开上下文菜单；
/// `drag:x0,y0,x1,y1` 按下、分 12 步拖动、松开；`zoom:x,y,factor` 在 (x, y) 处缩放（Ctrl / ⌘ + 滚轮）。
/// `wheel:x,y,dx,dy` 在 (x, y) 处滚动（点，正值让内容向右 / 向下移动）；`key:ArrowDown` 按下并松开一个键
/// （egui 键名）。
/// 每个元素是一帧的事件。不是这些命令时返回 `None`。
pub(super) fn debug_input_batches(command: &str) -> Option<Vec<Vec<egui::Event>>> {
    let (verb, rest) = command.trim().split_once(':')?;
    if verb == "key" {
        // 键名不是数字，单独解析：按下一帧、松开一帧（与真实键盘相同）。
        let key = egui::Key::from_name(rest.trim())?;
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        return Some(vec![vec![event(true)], vec![event(false)]]);
    }
    let v: Vec<f32> = rest
        .split(',')
        .map(|x| x.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .ok()?;
    let at = |x: f32, y: f32| egui::pos2(x, y);
    let button = |p: egui::Pos2, pressed: bool, button| egui::Event::PointerButton {
        pos: p,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    Some(match (verb, v.as_slice()) {
        ("pointer", [x, y]) => vec![vec![egui::Event::PointerMoved(at(*x, *y))]],
        ("click" | "right-click", [x, y]) => {
            let key = if verb == "right-click" {
                egui::PointerButton::Secondary
            } else {
                egui::PointerButton::Primary
            };
            let p = at(*x, *y);
            vec![
                vec![egui::Event::PointerMoved(p)],
                vec![button(p, true, key)],
                vec![button(p, false, key)],
            ]
        }
        ("double-click", [x, y]) => {
            let p = at(*x, *y);
            let key = egui::PointerButton::Primary;
            // 两次按下 / 松开放在同一帧：慢帧（debug 构建）下两次按下的间隔也不超过 egui 的双击时限。
            vec![
                vec![egui::Event::PointerMoved(p)],
                vec![
                    button(p, true, key),
                    button(p, false, key),
                    button(p, true, key),
                    button(p, false, key),
                ],
            ]
        }
        ("drag", [x0, y0, x1, y1]) => {
            let (a, b) = (at(*x0, *y0), at(*x1, *y1));
            let key = egui::PointerButton::Primary;
            let mut out = vec![
                vec![egui::Event::PointerMoved(a)],
                vec![button(a, true, key)],
            ];
            for i in 1..=12 {
                out.push(vec![egui::Event::PointerMoved(a.lerp(b, i as f32 / 12.0))]);
            }
            out.push(vec![button(b, false, key)]);
            out
        }
        ("wheel", [x, y, dx, dy]) => vec![
            vec![egui::Event::PointerMoved(at(*x, *y))],
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(*dx, *dy),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            }],
        ],
        ("zoom", [x, y, f]) => vec![
            vec![egui::Event::PointerMoved(at(*x, *y))],
            vec![egui::Event::Zoom(*f)],
        ],
        _ => return None,
    })
}

/// 等图表的调试截图最多等多久（之后照常截，图表还在准备也截）。
pub(super) const DEBUG_CAPTURE_SETTLE_TIMEOUT: Duration = Duration::from_secs(8);

/// 截图来源是否要等预览里的图表画好再截（切到预览的那一帧图表才开始准备）。
pub(super) fn debug_capture_waits_for_charts(source: &str) -> bool {
    matches!(source, "preview-file" | "preview-scroll-file")
}

pub(super) fn preview_scroll_capture_offset(command: &str) -> Option<f32> {
    command
        .strip_prefix("preview-scroll:")
        .and_then(|value| value.trim().parse::<f32>().ok())
        .map(|value| value.max(0.0))
}

pub(super) fn help_shortcut_event_pressed(
    event: &egui::Event,
    shortcut_modifier_down: bool,
) -> bool {
    let egui::Event::Key {
        key,
        physical_key,
        pressed: true,
        repeat: false,
        modifiers,
        ..
    } = event
    else {
        return false;
    };
    (shortcut_modifier_down || command_or_alt_shortcut_modifier(*modifiers))
        && (matches!(key, egui::Key::Period) || *physical_key == Some(egui::Key::Period))
}

/// Checks app-level Cmd/Alt shortcuts without accepting egui's Ctrl-as-command alias.
pub(super) fn command_or_alt_shortcut_modifier(modifiers: egui::Modifiers) -> bool {
    !modifiers.ctrl && (modifiers.alt || modifiers.mac_cmd || modifiers.command)
}

#[cfg(target_os = "macos")]
pub(super) fn help_shortcut_label() -> &'static str {
    "Cmd+. or Alt+."
}

#[cfg(not(target_os = "macos"))]
pub(super) fn help_shortcut_label() -> &'static str {
    "Alt+."
}

#[cfg(target_os = "macos")]
pub(super) fn help_shortcut_keys() -> &'static [&'static str] {
    &["Cmd+.", "Alt+."]
}

#[cfg(not(target_os = "macos"))]
pub(super) fn help_shortcut_keys() -> &'static [&'static str] {
    &["Alt+."]
}

pub(super) fn reviewer_helix_shortcut_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::X,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if command_or_alt_shortcut_modifier(*modifiers)
        ) || matches!(
            event,
            egui::Event::Key {
                physical_key: Some(egui::Key::X),
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if command_or_alt_shortcut_modifier(*modifiers)
        )
    }) || (input.key_pressed(egui::Key::X) && command_or_alt_shortcut_modifier(input.modifiers))
        || (input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Cut))
            && command_or_alt_shortcut_modifier(input.modifiers))
}

/// 绘制紧凑的状态提示点，例如绿色表示已连接。
pub(super) fn status_dot(ui: &mut Ui, color: Color32) {
    ant::badge_with(
        ui,
        "",
        ant::BadgeContent::Dot,
        ant::BadgeOptions {
            color: Some(color),
            ..Default::default()
        },
    );
}

/// 在状态栏文本之间绘制次要分隔符，例如 “main • agent”。
pub(super) fn separator_dot(ui: &mut Ui) {
    ant::typography(ui, ant::TextKind::Secondary, "•");
}
