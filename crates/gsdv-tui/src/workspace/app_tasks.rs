//! 后台任务派发和异步结果 glue。
//!
//! 本模块只负责把阻塞 IO、文件扫描、terminal 创建等工作派发到
//! 后台，并在完成后投递 `AppEvent`；不能直接从后台修改 UI 状态。

use super::*;

impl WorkspaceApp {
    /// Dispatches Markdown file loading and parsing away from update.
    pub(super) fn spawn_document_load_task(
        &self,
        ws: WorkspaceId,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    ) {
        let tx = self.app_event_tx.clone();
        let port = self.common.port.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let result = match tokio::fs::read_to_string(&absolute).await {
                Ok(text) => gsdv_core::task::spawn_blocking(move || shared::LoadedText {
                    outline_entries: markdown_outline_entries(&text),

                    text,
                })
                .await
                .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(AppEvent::DocumentLoaded {
                ws,
                path,
                absolute,
                markdown_outline_collapsed,
                result,
            });
            // The request is made by the task because completion may happen
            // after the dispatch-triggered frame has already been consumed.
            port.request_repaint();
        });
    }
}
