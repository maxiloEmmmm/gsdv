use super::*;
use termchart::source::stamp_of;

/// Responsive split placements, computed by each frontend from available content space.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PanelModalFit {
    /// Whether an automatic placement falls back to a modal.
    pub auto: bool,
    /// Whether a right split falls back to a modal.
    pub right: bool,
    /// Whether a bottom split falls back to a modal.
    pub bottom: bool,
}

/// 读 md 文件的前 `max` 字节（增长中的日志文件不整读），非 UTF-8 有损解码。
///
/// 只读普通文件：FIFO / 设备文件返回错误而不是阻塞。
pub fn read_md_file_bounded(path: &Path, max: usize) -> Result<String, String> {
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

/// Stat and read one panel-bound md file; blocking IO, background only.
///
/// Example: missing `notes.md` -> stamp `None`, text explains why it cannot be read.
pub fn load_panel_file(path: &Path) -> (FsStamp, String) {
    let stamp = stamp_of(path);
    let max = crate::panel::model::PanelLimits::default().max_md_bytes;
    // 读不到（不存在、不是普通文件）时显示原因，而不是一直 loading。
    let text = read_md_file_bounded(path, max)
        .unwrap_or_else(|error| format!("_cannot read `{}`: {error}_", path.display()));
    (stamp, text)
}

/// `data:image/png;base64,...` 解码后写入私有目录里的新文件（已存在则跳过）。
///
/// 目录先经 [`hook::ensure_private_dir`] 校验属主与权限；文件用 `create_new` +
/// `O_NOFOLLOW` 打开，不跟随预先放置的符号链接。
pub fn write_data_url(data: &str, path: &Path) -> anyhow::Result<()> {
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

impl PanelModalFit {
    /// Match the producer's layout to the available area. Example: short bottom split -> modal.
    pub fn is_modal(&self, layout: crate::panel::protocol::PanelLayout) -> bool {
        use crate::panel::protocol::PanelLayout;
        match layout {
            PanelLayout::Modal => true,
            PanelLayout::Auto => self.auto,
            PanelLayout::Right => self.right,
            PanelLayout::Bottom => self.bottom,
        }
    }
}

/// Refresh period of a running Live Panel's elapsed time.
pub const LIVE_PANEL_TICK: Duration = Duration::from_secs(1);

/// Shared panel actions operations for a workspace event loop.
impl WorkspaceController {
    /// A running, visible panel refreshes its elapsed time once a second.
    ///
    /// Example: running panel in the active workspace -> `Some(1s)`; none -> `None`.
    pub fn next_live_panel_tick_delay(&self) -> Option<Duration> {
        let workspace = self.current_workspace()?;
        self.panels
            .has_running_visible(&workspace.path)
            .then_some(LIVE_PANEL_TICK)
    }
    /// Reconcile the current panel with its workspace's stack entry. Stream updates preserve its ID.
    ///
    /// The desktop hides modal panels in spotlight; a terminal page always shows them.
    /// Example: panel p turns modal at this window size -> LivePanel(p) layer pushed.
    pub fn sync_live_panel_overlay(&mut self) {
        let route = self.router.current();
        let available = route.page.is_some() || !route.spotlight;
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
    pub fn hide_live_panel_modal(&mut self) {
        if let Some(AppLayer::LivePanel(id)) = self.layer(LayerKind::LivePanel) {
            let cmd = crate::panel::host::PanelUiCommand::Hide(id.clone());
            self.handle_panel_event(PanelAppEvent::Ui(cmd));
        }
    }
    /// Bind a user command to its modal instance when applicable. Example: delayed close -> old ID.
    pub fn live_panel_command_event(
        id: Option<uiloop::OverlayId>,
        command: crate::panel::host::PanelUiCommand,
    ) -> AppEvent {
        match id {
            Some(id) => AppEvent::LivePanelCommand(id, command),
            None => AppEvent::Panel(PanelAppEvent::Ui(command)),
        }
    }
    /// 合并面板事件（drain 内：只改内存状态，慢工作派发到后台）。
    pub fn handle_panel_event(&mut self, event: PanelAppEvent) {
        if let PanelAppEvent::FileLoaded {
            workspace,
            panel,
            path,
            stamp,
            ..
        } = &event
        {
            let key = (workspace.clone(), panel.clone(), path.clone());
            match self.panel_files.get_mut(&key) {
                Some(seen) => *seen = Some(*stamp),
                // 读取期间面板已解绑：丢弃迟到的内容。
                None => return,
            }
        }
        if let PanelAppEvent::Ui(command) = &event
            && self.handle_document_command(command)
        {
            return;
        }
        if let PanelAppEvent::Restored { workspace, saved } = &event {
            self.panel_store.restored(workspace, saved);
        }
        let index = self.active_workspace();
        let parts = &mut *self;
        let known = parts
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .map(|workspace| workspace.path.as_path())
            .collect::<Vec<_>>();
        let active = parts
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .map(|workspace| workspace.path.as_path());
        let before = parts.panels.rev();
        let work = parts.panels.handle(event, &known, active, Instant::now());
        if self.panels.rev() != before {
            self.sync_live_panel_overlay();
            self.render_dirty = true;
        }
        for (workspace, item) in work {
            self.dispatch_panel_work(workspace, item);
        }
        for request in self.panels.take_saves() {
            self.save_doc_panels(request);
        }
    }
    /// 当前 workspace 的面板。
    pub fn active_workspace_panels(&self) -> Option<&WorkspacePanels> {
        let workspace = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.data)?;
        self.panels.workspace(&workspace.path)
    }
    /// workspace 关闭：丢弃它的面板与连接、md 文件绑定，释放 data URL 图片。
    pub fn close_workspace_panels(&mut self, workspace: &Path) {
        for item in self.panels.remove_workspace(workspace) {
            self.dispatch_panel_work(workspace.to_path_buf(), item);
        }
        self.panel_store.forget(workspace);
        // 兜底：任何残留的该 workspace 文件绑定。
        self.panel_files.retain(|(ws, _, _), _| ws != workspace);
        self.render_dirty = true;
    }
    pub fn dispatch_panel_work(&mut self, workspace: PathBuf, work: PanelWork) {
        match work {
            PanelWork::WatchFile { panel, path } => {
                let key = (workspace, panel, path);
                // 再次绑定同一文件（agent 重新 `panel open --md-file`）也是检查时机：变了才重读。
                let mode = if self.panel_files.contains_key(&key) {
                    FileCheckMode::Stat
                } else {
                    self.panel_files.insert(key.clone(), None);
                    FileCheckMode::Force
                };
                self.spawn_panel_file_loads(vec![key], mode);
            }
            PanelWork::UnwatchPanel { panel } => {
                self.panel_files
                    .retain(|(ws, id, _), _| *ws != workspace || *id != panel);
            }
            PanelWork::UnwatchFile { panel, path } => {
                self.panel_files.remove(&(workspace, panel, path));
            }
            PanelWork::LoadImage { path } => {
                // 面板重新设置同一路径：后台按 mtime + 长度判断是否需要重新解码。
                self.refresh_local_image(path);
            }
            PanelWork::ReleaseImage { path } => {
                self.release_local_image(&path);
                crate::task::spawn_on(&self.workspace.background_runtime, async move {
                    let _ = tokio::fs::remove_file(&path).await;
                });
            }
            PanelWork::MeasureMarkdown { panel, rev, text } => {
                // 整篇解析不在 drain 里做：后台测完再以事件写回。
                let tx = self.events.clone();
                crate::task::spawn_on(&self.workspace.background_runtime, async move {
                    let natural = tokio::task::spawn_blocking(move || {
                        crate::panel::measure::markdown_natural(&text)
                    })
                    .await;
                    if let Ok(natural) = natural {
                        let _ = tx.send(AppEvent::Panel(PanelAppEvent::MarkdownMeasured {
                            workspace,
                            panel,
                            rev,
                            natural,
                        }));
                    }
                });
            }
            PanelWork::MaterializeImage { data, path } => {
                let tx = self.events.clone();
                crate::task::spawn_on(&self.workspace.background_runtime, async move {
                    let written = crate::task::spawn_blocking({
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
    /// Re-read panel-bound md files at a check moment; `Stat` reads only changed ones.
    ///
    /// Example: Claude rewrote `plan.md` shown in a panel -> its hook check reloads that panel.
    pub fn check_panel_files(&self, mode: FileCheckMode) {
        if self.panel_files.is_empty() {
            return;
        }
        let keys = self.panel_files.keys().cloned().collect();
        self.spawn_panel_file_loads(keys, mode);
    }
    /// Read panel files off the UI thread; each result returns as `PanelAppEvent::FileLoaded`.
    ///
    /// Example: `Stat` with an unchanged stamp -> no read, no event.
    pub fn spawn_panel_file_loads(
        &self,
        keys: Vec<(PathBuf, String, PathBuf)>,
        mode: FileCheckMode,
    ) {
        let jobs: Vec<_> = keys
            .into_iter()
            .map(|key| {
                let seen = self.panel_files.get(&key).copied().flatten();
                (key, seen)
            })
            .collect();
        let tx = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let loaded = crate::task::spawn_blocking(move || {
                note_file_check("fs.check_panels");
                jobs.into_iter()
                    .filter(|(key, seen)| {
                        mode == FileCheckMode::Force || *seen != Some(stamp_of(&key.2))
                    })
                    .map(|(key, _)| {
                        let (stamp, text) = load_panel_file(&key.2);
                        (key, stamp, text)
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            for ((workspace, panel, path), stamp, text) in loaded {
                let event = PanelAppEvent::FileLoaded {
                    workspace,
                    panel,
                    path,
                    stamp,
                    text,
                };
                if tx.send(AppEvent::Panel(event)).is_err() {
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "panel_actions_test.rs"]
mod panel_actions_test;
