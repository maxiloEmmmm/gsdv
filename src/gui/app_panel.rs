//! Live Panel 事件合并与后台工作派发（TUI / GUI 共用）。

use super::*;
use crate::gui::panel::host::PanelAppEvent;
use crate::gui::panel::model::{PanelWork, WorkspacePanels};

/// md 文件轮询间隔。
const PANEL_FILE_POLL: Duration = Duration::from_millis(300);

/// Responsive split placements, computed by each frontend from available content space.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct PanelModalFit {
    /// Whether an automatic placement falls back to a modal.
    pub(super) auto: bool,
    /// Whether a right split falls back to a modal.
    pub(super) right: bool,
    /// Whether a bottom split falls back to a modal.
    pub(super) bottom: bool,
}

impl PanelModalFit {
    /// Match the producer's layout to the available area. Example: short bottom split -> modal.
    fn is_modal(&self, layout: crate::gui::panel::protocol::PanelLayout) -> bool {
        use crate::gui::panel::protocol::PanelLayout;
        match layout {
            PanelLayout::Modal => true,
            PanelLayout::Auto => self.auto,
            PanelLayout::Right => self.right,
            PanelLayout::Bottom => self.bottom,
        }
    }
}

impl GsdvGuiApp {
    /// Reconcile the current panel with its workspace's stack entry. Stream updates preserve its ID.
    pub(super) fn sync_live_panel_overlay(&mut self) {
        let route = self.router.current();
        let available =
            route.tui_page.is_some() || (route.route == Route::Workspace && !route.spotlight);
        let next = self
            .active_workspace_panels()
            .and_then(WorkspacePanels::visible)
            .filter(|panel| available && self.panel_modal_fit.is_modal(panel.layout()))
            .map(|panel| panel.id.as_str());
        let old = match self.layer(LayerKind::LivePanel) {
            Some(AppLayer::LivePanel(id)) => Some(id.as_str()),
            _ => None,
        };
        if old != next {
            let layer = next.map(|id| AppLayer::LivePanel(id.to_owned()));
            self.set_layer(LayerKind::LivePanel, layer);
            self.render_dirty = true;
        }
    }

    /// Hide a modal panel while retaining its data for F3. Example: Escape in panel p -> Hide(p).
    pub(super) fn hide_live_panel_modal(&mut self) {
        if let Some(AppLayer::LivePanel(id)) = self.layer(LayerKind::LivePanel) {
            let cmd = crate::gui::panel::host::PanelUiCommand::Hide(id.clone());
            self.handle_panel_event(PanelAppEvent::Ui(cmd));
        }
    }

    /// Bind a user command to its modal instance when applicable. Example: delayed close -> old ID.
    pub(super) fn live_panel_command_event(
        id: Option<uiloop::OverlayId>,
        command: crate::gui::panel::host::PanelUiCommand,
    ) -> AppEvent {
        match id {
            Some(id) => AppEvent::LivePanelCommand(id, command),
            None => AppEvent::Panel(PanelAppEvent::Ui(command)),
        }
    }
    /// 合并面板事件（drain 内：只改内存状态，慢工作派发到后台）。
    pub(super) fn handle_panel_event(&mut self, event: PanelAppEvent) {
        let known = self
            .workspaces
            .iter()
            .map(|workspace| workspace.path.as_path())
            .collect::<Vec<_>>();
        let active = self
            .workspaces
            .get(self.active_workspace())
            .map(|workspace| workspace.path.as_path());
        let before = self.panels.rev();
        let work = self.panels.handle(event, &known, active, Instant::now());
        if self.panels.rev() != before {
            self.sync_live_panel_overlay();
            self.render_dirty = true;
        }
        for (workspace, item) in work {
            self.dispatch_panel_work(workspace, item);
        }
    }

    /// 当前 workspace 的面板。
    pub(super) fn active_workspace_panels(&self) -> Option<&WorkspacePanels> {
        let workspace = self.workspaces.get(self.active_workspace())?;
        self.panels.workspace(&workspace.path)
    }

    /// workspace 关闭：丢弃它的面板与连接，停止 md 轮询、释放 data URL 图片。
    pub(super) fn close_workspace_panels(&mut self, workspace: &Path) {
        for item in self.panels.remove_workspace(workspace) {
            self.dispatch_panel_work(workspace.to_path_buf(), item);
        }
        // 兜底：任何残留的该 workspace 轮询任务。
        self.panel_file_watches.retain(|(ws, _, _), stop| {
            let matches = ws == workspace;
            if matches {
                stop.store(true, Ordering::Relaxed);
            }
            !matches
        });
        self.render_dirty = true;
    }

    fn dispatch_panel_work(&mut self, workspace: PathBuf, work: PanelWork) {
        match work {
            PanelWork::WatchFile { panel, path } => {
                let key = (workspace.clone(), panel.clone(), path.clone());
                if self.panel_file_watches.contains_key(&key) {
                    return;
                }
                let stop = Arc::new(AtomicBool::new(false));
                self.panel_file_watches.insert(key, stop.clone());
                let tx = self.app_event_tx.clone();
                let max = crate::gui::panel::model::PanelLimits::default().max_md_bytes;
                self.background_runtime.spawn(async move {
                    let mut last = None;
                    while !stop.load(Ordering::Relaxed) {
                        let stamp = tokio::fs::metadata(&path)
                            .await
                            .map(|meta| (meta.modified().ok(), meta.len()))
                            .map_err(|error| error.to_string());
                        if last.as_ref() != Some(&stamp) {
                            let read = {
                                let path = path.clone();
                                tokio::task::spawn_blocking(move || {
                                    read_md_file_bounded(&path, max)
                                })
                                .await
                            };
                            // 读不到（不存在、不是普通文件）时显示原因，而不是一直 loading。
                            let text = match read.map_err(|error| error.to_string()) {
                                Ok(Ok(text)) => text,
                                Ok(Err(error)) | Err(error) => {
                                    format!("_cannot read `{}`: {error}_", path.display())
                                }
                            };
                            last = Some(stamp);
                            let event = PanelAppEvent::FileLoaded {
                                workspace: workspace.clone(),
                                panel: panel.clone(),
                                path: path.clone(),
                                text,
                            };
                            if tx.send(AppEvent::Panel(event)).is_err() {
                                return;
                            }
                        }
                        tokio::time::sleep(PANEL_FILE_POLL).await;
                    }
                });
            }
            PanelWork::UnwatchPanel { panel } => {
                self.panel_file_watches.retain(|(ws, id, _), stop| {
                    let matches = *ws == workspace && *id == panel;
                    if matches {
                        stop.store(true, Ordering::Relaxed);
                    }
                    !matches
                });
            }
            PanelWork::UnwatchFile { panel, path } => {
                if let Some(stop) =
                    self.panel_file_watches
                        .remove(&(workspace.clone(), panel, path))
                {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            PanelWork::LoadImage { path } => {
                // 面板重新设置同一路径：后台按 mtime + 长度判断是否需要重新解码。
                self.refresh_local_image(path);
            }
            PanelWork::ReleaseImage { path } => {
                self.local_images.release(&path);
                self.background_runtime.spawn(async move {
                    let _ = tokio::fs::remove_file(&path).await;
                });
            }
            PanelWork::MaterializeImage { data, path } => {
                let tx = self.app_event_tx.clone();
                self.background_runtime.spawn(async move {
                    let written = tokio::task::spawn_blocking({
                        let path = path.clone();
                        move || write_data_url(&data, &path)
                    })
                    .await;
                    if matches!(written, Ok(Ok(()))) {
                        let _ = tx.send(AppEvent::RequestLocalImage {
                            path,
                            gallery: false,
                        });
                    }
                });
            }
        }
    }
}

/// 读 md 文件的前 `max` 字节（增长中的日志文件不整读），非 UTF-8 有损解码。
///
/// 只读普通文件：FIFO / 设备文件返回错误而不是阻塞。
pub(super) fn read_md_file_bounded(path: &Path, max: usize) -> Result<String, String> {
    let (bytes, _) = local_image::read_regular_file_bounded_head(path, max as u64)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if bytes.len() == max {
        // 截断可能切在多字节字符中间：去掉末尾的替换符。
        while text.ends_with('\u{FFFD}') {
            text.pop();
        }
    }
    Ok(text)
}

/// `data:image/png;base64,...` 解码后写入私有目录里的新文件（已存在则跳过）。
///
/// 目录先经 [`hook::ensure_private_dir`] 校验属主与权限；文件用 `create_new` +
/// `O_NOFOLLOW` 打开，不跟随预先放置的符号链接。
pub(super) fn write_data_url(data: &str, path: &Path) -> anyhow::Result<()> {
    use base64::Engine;
    use std::io::Write;
    let encoded = data
        .split_once(";base64,")
        .map(|(_, encoded)| encoded)
        .ok_or_else(|| anyhow::anyhow!("only base64 data URLs are supported"))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded.trim())?;
    if let Some(parent) = path.parent() {
        hook::ensure_private_dir(parent)?;
    }
    match hook::create_private_file(path) {
        Ok(mut file) => file.write_all(&bytes)?,
        // 同内容（文件名是数据哈希）已写过。
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if !fs::symlink_metadata(path)?.file_type().is_file() {
                anyhow::bail!("{} is not a regular file", path.display());
            }
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[cfg(test)]
#[path = "app_panel_test.rs"]
mod app_panel_test;
