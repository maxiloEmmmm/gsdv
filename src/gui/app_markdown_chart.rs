//! Markdown 预览 ```` ```chart ```` 块的 AppEvent 处理与后台构建派发。
//!
//! 状态与绘制在 `markdown_chart`；这里只做事件处理（合并状态、派发后台任务），
//! 不做解析、IO 或 prepare。

use super::*;
use std::sync::Arc;

impl GsdvGuiApp {
    /// 按文档最新解析结果同步 chart 块（`MarkdownParsed` / `DocumentLoaded` 之后调用）。
    ///
    /// 只遍历已解析的 blocks；构建由预览绘制按需请求（Editor 模式与 TUI 不构建）。
    pub(super) fn sync_document_charts(&mut self, index: usize) {
        if let Some(document) = self.documents.get_mut(index)
            && document
                .markdown_charts
                .sync(&document.markdown_preview_blocks)
        {
            invalidate_preview_metrics(document);
        }
    }

    /// 处理预览发来的 chart 命令：`Prepare` 派发后台构建，其余只改块状态。
    pub(super) fn apply_markdown_chart_command(
        &mut self,
        index: usize,
        id: u64,
        command: markdown_chart::MarkdownChartCommand,
    ) {
        let Some(document) = self.documents.get_mut(index) else {
            return;
        };
        if let markdown_chart::MarkdownChartCommand::Prepare { background } = command {
            if let Some(source) = document.markdown_charts.begin_prepare(id, &background) {
                self.spawn_markdown_chart_build(index, id, source, background);
            }
            return;
        }
        if document.markdown_charts.apply_command(id, command) {
            invalidate_preview_metrics(document);
        }
    }

    /// 合并后台构建结果；块已消失或主题背景过期时丢弃。
    pub(super) fn apply_markdown_chart_prepared(
        &mut self,
        index: usize,
        id: u64,
        background: Arc<str>,
        result: Result<markdown_chart::PreparedChart, String>,
    ) {
        let Some(document) = self.documents.get_mut(index) else {
            return;
        };
        if document
            .markdown_charts
            .apply_prepared(id, &background, result)
        {
            invalidate_preview_metrics(document);
        }
    }

    /// 后台解析 spec、注入主题背景并 prepare，完成后投递 `MarkdownChartPrepared`。
    fn spawn_markdown_chart_build(
        &self,
        index: usize,
        id: u64,
        source: Arc<str>,
        background: Arc<str>,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let build_background = background.clone();
            let result = tokio::task::spawn_blocking(move || {
                markdown_chart::PreparedChart::build(&source, &build_background)
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result);
            let _ = tx.send(AppEvent::MarkdownChartPrepared {
                index,
                id,
                background,
                result,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 把一次预览绘制收集的命令投递成 AppEvent。
    ///
    /// egui 会丢弃的 pass 不投递（multipass 会重跑同一帧，避免同一次点击被应用两次）。
    pub(super) fn queue_markdown_chart_commands(
        &self,
        ctx: &egui::Context,
        index: usize,
        commands: Vec<(u64, markdown_chart::MarkdownChartCommand)>,
        next_frame: Option<std::time::Instant>,
    ) {
        if ctx.will_discard() {
            return;
        }
        for (id, command) in commands {
            self.queue_app_event(AppEvent::MarkdownChartCommand { index, id, command });
        }
        if let Some(at) = next_frame {
            // 动画唤醒：只请求重绘，不带业务状态。
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
    }
}

/// chart 块高度可能变化：下一帧重新测量预览。
fn invalidate_preview_metrics(document: &mut DocumentState) {
    document.markdown_preview_metrics = None;
    document.markdown_preview_metrics_width = 0.0;
}
