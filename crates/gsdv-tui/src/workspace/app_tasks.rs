//! 后台任务派发和异步结果 glue。
//!
//! 本模块只负责把阻塞 IO、文件扫描、terminal 创建等工作派发到
//! 后台，并在完成后投递 `AppEvent`；不能直接从后台修改 UI 状态。

use super::*;
use crate::workspace::hook;
use similar::TextDiff;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

impl WorkspaceApp {
    /// 派发设置 UI 控件请求的持久化任务。
    pub(super) fn process_pending_settings_side_effects(&mut self, ctx: &FrontendWake) {
        if self.common.pending_runtime_settings_save {
            self.common.pending_runtime_settings_save = false;
            // 设置编辑已入队；禁用时在同一 drain 内复位时钟并移除旧的休息浮层。
            if !self.common.runtime_settings.pomodoro_enabled {
                self.common.pomodoro.start_working(Instant::now());
            }
            self.sync_pomodoro_overlay();
            self.spawn_runtime_settings_save(self.common.runtime_settings.clone());
        }
        if self.common.pending_language_settings_save {
            self.common.pending_language_settings_save = false;
            self.spawn_app_language_save(self.common.app_language);
        }
        if self.common.pending_font_settings_save {
            self.common.pending_font_settings_save = false;

            self.spawn_font_settings_save(self.font_settings.clone());
        }
        if self.common.pending_network_settings_save {
            self.common.pending_network_settings_save = false;
            self.spawn_network_settings_save(self.common.workspace.network_settings.clone());
        }
        if self.common.pending_remote_server_restart {
            self.common.pending_remote_server_restart = false;
            self.restart_remote_server(ctx, true);
        }
        if self.common.pending_default_agent_kind_save {
            self.common.pending_default_agent_kind_save = false;
            self.spawn_default_agent_kind_save(self.common.default_agent_kind);
        }
    }

    /// Dispatches Markdown file loading and parsing away from update.
    pub(super) fn spawn_document_load_task(
        &self,
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let fonts = self.common.app_repaint_ctx.clone();
        let dark = self.common.workspace.theme_mode == theme::ThemeMode::Dark;
        let origin = self.markdown_origin(Some(&absolute));
        self.common.workspace.background_runtime.spawn(async move {
            let result = match tokio::fs::read_to_string(&absolute).await {
                Ok(text) => tokio::task::spawn_blocking(move || LoadedDocument {
                    outline_entries: markdown_outline_entries(&text),

                    text,
                })
                .await
                .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(AppEvent::DocumentLoaded {
                index,
                path,
                absolute,
                markdown_outline_collapsed,
                result,
            });
            // The request is made by the task because completion may happen
            // after the dispatch-triggered frame has already been consumed.
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }
}

pub(super) use shared::tasks::*;
