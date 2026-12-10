//! 截图请求和截图保存入口。
//!
//! 本模块只处理截图路径、debug capture 命令和 egui screenshot 请求；
//! 图片写盘仍通过后台任务完成。

use super::*;

/// 截图请求文件名，位于截图目录下，例如 target/gsdv-screenshots/capture.request。
pub(super) const SCREENSHOT_REQUEST_FILE: &str = "capture.request";
/// 截图请求文件的轮询间隔。
pub(super) const SCREENSHOT_REQUEST_POLL_INTERVAL: Duration = Duration::from_millis(250);
/// 打开截图请求文件轮询的环境变量，例如 GSDV_SCREENSHOT_REQUEST_POLL=1。
const SCREENSHOT_REQUEST_POLL_ENV: &str = "GSDV_SCREENSHOT_REQUEST_POLL";
/// 等图表的调试截图最多等多久（之后照常截，图表还在准备也截）。
pub(super) const DEBUG_CAPTURE_SETTLE_TIMEOUT: Duration = Duration::from_secs(8);

/// egui 截图请求的用途。
#[derive(Debug, Clone)]
pub(super) enum ScreenshotPurpose {
    /// 普通截图：落盘并复制到剪贴板。
    UserCapture {
        /// 截图落盘路径。
        path: PathBuf,
    },
}

/// 是否开启截图请求文件轮询，例如 GSDV_SCREENSHOT_REQUEST_POLL=on -> true。
pub(super) fn screenshot_request_poll_enabled() -> bool {
    env::var_os(SCREENSHOT_REQUEST_POLL_ENV)
        .and_then(|value| value.into_string().ok())
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "on"))
}

impl GsdvGuiApp {
    /// 截图轮询的下一个截止时间，例如上次轮询 100ms 前 -> 150ms；未开启轮询 -> None。
    pub(super) fn next_screenshot_poll_delay(&self) -> Option<Duration> {
        self.screenshot_request_poll_enabled.then(|| {
            crate::workspace::perf_log::count("app.next_update.screenshot_poll");
            duration_until_due(
                self.last_screenshot_request_poll,
                SCREENSHOT_REQUEST_POLL_INTERVAL,
            )
        })
    }

    /// GUI 的最近业务截止时间：共享截止时间与截图轮询取较早者，例如 4s 与 250ms -> 250ms。
    pub(super) fn next_gui_update_delay(&self) -> Option<Duration> {
        min_optional_duration(
            self.ctl.next_update_delay(),
            self.next_screenshot_poll_delay(),
        )
    }

    /// 处理 input runtime 投递的截图结果。
    pub(super) fn handle_screenshot_captured(
        &mut self,
        ctx: &egui::Context,
        purpose: Option<ScreenshotPurpose>,
        image: Arc<egui::ColorImage>,
    ) {
        match purpose {
            Some(ScreenshotPurpose::UserCapture { path }) => {
                self.save_user_screenshot_capture(ctx, path, image);
            }
            None => {
                let path = self.next_screenshot_path("event");
                self.save_user_screenshot_capture(ctx, path, image);
            }
        }
    }

    /// 保存用户显式触发的截图，并复制图片到剪贴板。
    fn save_user_screenshot_capture(
        &self,
        ctx: &egui::Context,
        path: PathBuf,
        image: Arc<egui::ColorImage>,
    ) {
        // 触发条件：用户在 Agent 等界面触发截图复制。
        // 不能只保存文件：系统剪贴板需要显式写入图片命令。
        // 防止快捷键截图后只能找到文件、无法直接粘贴图片。
        ctx.copy_image((*image).clone());
        self.spawn_screenshot_save_task(path, image);
    }

    pub(super) fn handle_screenshot_request_file(&mut self, ctx: &egui::Context) {
        if !self.screenshot_request_poll_enabled {
            return;
        }
        if self.screenshot_request_read_in_flight {
            return;
        }
        if self.last_screenshot_request_poll.elapsed() < SCREENSHOT_REQUEST_POLL_INTERVAL {
            return;
        }
        self.last_screenshot_request_poll = Instant::now();
        if let Some((source, deadline)) = self.pending_debug_capture {
            let settled = self
                .active_view()
                .is_none_or(|view| view.markdown_charts.settled());
            if settled || Instant::now() >= deadline {
                self.pending_debug_capture = None;
                self.request_egui_screenshot(ctx, source);
            }
            return;
        }
        self.spawn_screenshot_request_load_task(ctx);
    }

    pub(super) fn apply_debug_capture_command(
        &mut self,
        ctx: &egui::Context,
        command: &str,
    ) -> &'static str {
        if apply_debug_window_focus_command(command) {
            if command.trim() == "focus:on" {
                // 与真实窗口获得焦点相同：egui-winit 在焦点变化时投递 WindowFocused。
                self.debug_input
                    .push_back(vec![egui::Event::WindowFocused(true)]);
            }
            self.ctl.request_app_repaint();
            return "focus-file";
        }
        if apply_debug_anim_pin_command(command) {
            self.ctl.request_app_repaint();
            return "anim-file";
        }
        if let Some(batches) = debug_input_batches(command) {
            self.debug_input.extend(batches);
            return "input-file";
        }
        if let Some(scroll_y) = preview_scroll_capture_offset(command) {
            self.set_center_mode(CenterMode::Preview);
            if let Some(view) = self.active_view_mut() {
                view.markdown_scroll_y = scroll_y;
            }
            return "preview-scroll-file";
        }

        match command {
            "agent" => {
                self.set_center_mode(CenterMode::Agent);
                "agent-file"
            }
            "terminal" => {
                self.ctl
                    .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
                self.queue_frontend_event(AppEvent::Workspace(
                    WorkspaceEvent::SyncTerminalEventRepaintFlags,
                ));
                "terminal-file"
            }
            "editor" => {
                self.set_center_mode(CenterMode::Editor);
                "editor-file"
            }
            "preview" => {
                self.set_center_mode(CenterMode::Preview);
                "preview-file"
            }
            "workspace" => "workspace-file",
            "spotlight" => {
                self.ctl.enter_spotlight_mode();
                "spotlight-file"
            }
            _ => "file",
        }
    }

    pub(super) fn toggle_markdown_editor_preview(&mut self) {
        if self.workflow_task_surface_visible() {
            let active_index = self.ctl.active_workspace();
            if let Some(state) = self
                .ctl
                .workspace
                .slots
                .get_mut(active_index)
                .map(|slot| &mut slot.workflow)
            {
                state.preview_fragments = !state.preview_fragments;
            }
            return;
        }
        let Some(workspace) = self.ctl.current_workspace_mut() else {
            return;
        };
        let mode = match workspace.center_mode {
            CenterMode::Editor => CenterMode::Preview,
            CenterMode::Preview => CenterMode::Editor,
            CenterMode::Agent | CenterMode::Terminal => return,
        };
        workspace.previous_center_mode = mode;
        self.ctl
            .set_workspace_mode(self.ctl.active_workspace(), mode);
    }

    /// 请求 egui 截图；截图完成时回调投递 `AppEvent::ScreenshotCaptured`。
    pub(super) fn request_egui_screenshot(&mut self, ctx: &egui::Context, source: &str) {
        let path = self.next_screenshot_path(source);
        let tx = self.app_event_tx.clone();
        let purpose = ScreenshotPurpose::UserCapture { path };
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let _ = tx.send(AppEvent::ScreenshotCaptured {
                    purpose: Some(purpose),
                    image,
                });
            }),
        ));
        self.ctl.request_app_repaint();
    }

    pub(super) fn next_screenshot_path(&mut self, source: &str) -> PathBuf {
        self.screenshot_sequence = self.screenshot_sequence.saturating_add(1);
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or_default();
        let mode = self
            .ctl
            .current_workspace()
            .map(|workspace| match workspace.center_mode {
                CenterMode::Agent => "agent",
                CenterMode::Terminal => "terminal",
                CenterMode::Editor => "editor",
                CenterMode::Preview => "preview",
            })
            .unwrap_or("empty");
        screenshot_dir().join(format!(
            "gsdv-{millis}-{mode}-{source}-{}.png",
            self.screenshot_sequence
        ))
    }
}
