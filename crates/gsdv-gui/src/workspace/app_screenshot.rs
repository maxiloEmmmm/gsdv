//! 用户截图（快捷键）的请求与保存入口。
//!
//! 本模块只处理截图路径和 egui screenshot 请求；
//! 图片写盘仍通过后台任务完成。

use super::*;

impl GsdvGuiApp {
    /// 处理截图回调投递的结果：复制图片到剪贴板，并在后台落盘。
    ///
    /// 示例：`gsdv-…-agent-shortcut-1.png` + 窗口图像 -> 剪贴板有图，稍后 `ScreenshotSaved`。
    pub(super) fn handle_screenshot_captured(
        &self,
        ctx: &egui::Context,
        path: Option<PathBuf>,
        image: Arc<egui::ColorImage>,
    ) {
        // 触发条件：用户在 Agent 等界面触发截图复制。
        // 不能只保存文件：系统剪贴板需要显式写入图片命令。
        // 防止快捷键截图后只能找到文件、无法直接粘贴图片。
        ctx.copy_image((*image).clone());
        if let Some(path) = path {
            self.spawn_screenshot_save_task(path, image);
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
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let _ = tx.send(AppEvent::ScreenshotCaptured { path, image });
            }),
        ));
        self.ctl.request_app_repaint();
    }

    /// 分配下一张截图的路径，适用于快捷键截图。
    ///
    /// 示例：Agent 界面 + `hotkey` -> `~/.gsdv/screenshots/gsdv-<ms>-agent-hotkey-1.png`；未启用 store -> `None`。
    fn next_screenshot_path(&mut self, source: &str) -> Option<PathBuf> {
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
        Some(screenshot_dir()?.join(format!(
            "gsdv-{millis}-{mode}-{source}-{}.png",
            self.screenshot_sequence
        )))
    }
}
