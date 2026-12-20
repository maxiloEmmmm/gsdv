use super::*;
use similar::TextDiff;

/// 返回 terminal runtime sink 事件的性能日志标签。
pub fn terminal_runtime_sink_event_label(kind: TerminalRuntimeEventKind) -> &'static str {
    match kind {
        TerminalRuntimeEventKind::Output => "terminal.sink.output",
        TerminalRuntimeEventKind::StateChanged => "terminal.sink.state_changed",
        TerminalRuntimeEventKind::Repaint => "terminal.sink.repaint",
    }
}

/// 删除关闭 workspace 时需要清理的 app sidecar。
pub fn delete_workspace_close_sidecars(workspace_path: &Path) -> Result<(), String> {
    data::delete_workspace_memo(workspace_path)
        .map_err(|error| format!("Memo file could not be deleted: {error}"))?;
    data::delete_workspace_subagents(workspace_path)
        .map_err(|error| format!("Subagent file could not be deleted: {error}"))?;
    data::delete_workspace_outline_favorites(workspace_path)
        .map_err(|error| format!("Favorite file could not be deleted: {error}"))?;
    data::delete_workspace_recent_markdowns(workspace_path)
        .map_err(|error| format!("Recent markdown file could not be deleted: {error}"))?;
    data::delete_workspace_markdown_diffs(workspace_path)
        .map_err(|error| format!("Markdown diff history could not be deleted: {error}"))?;
    data::delete_workspace_terminal_history(workspace_path)
        .map_err(|error| format!("Terminal history could not be deleted: {error}"))
}

/// Saves one unified diff file for a successful Markdown save.
pub async fn save_markdown_diff_history(
    workspace_root: &Path,
    path: &Path,
    absolute: &Path,
    previous_text: &str,
    text: &str,
) -> Result<(), String> {
    if previous_text == text {
        return Ok(());
    }
    let diff = markdown_save_diff(path, previous_text, text);
    if diff.is_empty() {
        return Ok(());
    }
    let Some(dir) = data::workspace_markdown_diffs_dir(workspace_root) else {
        return Ok(());
    };
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| format!("Failed to create {}: {error}", dir.display()))?;
    let file_prefix = data::stable_path_hash(absolute);
    let path = next_markdown_diff_path(&dir, &file_prefix).await?;
    tokio::fs::write(&path, diff.as_bytes())
        .await
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))?;
    prune_markdown_diff_history(&dir).await
}

/// Builds the unified diff body stored for one Markdown save.
pub fn markdown_save_diff(path: &Path, previous_text: &str, text: &str) -> String {
    let label = path.to_string_lossy();
    TextDiff::from_lines(previous_text, text)
        .unified_diff()
        .header(&format!("a/{label}"), &format!("b/{label}"))
        .to_string()
}

/// Creates a path-hash-prefixed diff path without overwriting same-millisecond saves.
pub async fn next_markdown_diff_path(dir: &Path, file_prefix: &str) -> Result<PathBuf, String> {
    let timestamp = crate::file_sink::now_ms();
    for suffix in 0..1000usize {
        let name = if suffix == 0 {
            format!("{file_prefix}-{timestamp}.diff")
        } else {
            format!("{file_prefix}-{timestamp}-{suffix}.diff")
        };
        let path = dir.join(name);
        if !tokio::fs::try_exists(&path)
            .await
            .map_err(|error| format!("Failed to inspect {}: {error}", path.display()))?
        {
            return Ok(path);
        }
    }
    Err(format!(
        "Failed to allocate Markdown diff file under {}",
        dir.display()
    ))
}

/// Keeps only the newest workspace-level Markdown diff files.
pub async fn prune_markdown_diff_history(dir: &Path) -> Result<(), String> {
    let mut entries = tokio::fs::read_dir(dir)
        .await
        .map_err(|error| format!("Failed to read {}: {error}", dir.display()))?;
    let mut diff_paths = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| format!("Failed to read {}: {error}", dir.display()))?
    {
        let path = entry.path();
        let is_diff = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("diff"));
        if is_diff {
            diff_paths.push(path);
        }
    }
    if diff_paths.len() <= MARKDOWN_DIFF_HISTORY_LIMIT {
        return Ok(());
    }
    diff_paths.sort();
    let remove_count = diff_paths.len() - MARKDOWN_DIFF_HISTORY_LIMIT;
    for path in diff_paths.into_iter().take(remove_count) {
        tokio::fs::remove_file(&path)
            .await
            .map_err(|error| format!("Failed to remove {}: {error}", path.display()))?;
    }
    Ok(())
}

/// 运行平台相关 hook server。
pub async fn run_external_hook_server(
    tx: AppEventSender,
    repaint_ctx: FrontendPort,
) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use tokio::io::AsyncReadExt;
        use tokio::net::UnixListener;

        use std::os::unix::fs::PermissionsExt;

        let socket_dir = hook::app_hook_socket_dir();
        hook::ensure_private_dir(&socket_dir)?;
        let endpoint = hook::app_hook_endpoint();
        let _ = std::fs::remove_file(&endpoint);
        let swept = hook::sweep_stale_sockets(&socket_dir);
        if swept > 0 {
            hook::hook_info(format_args!("server removed {swept} stale sockets"));
        }
        let listener = UnixListener::bind(&endpoint)?;
        std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o600))?;
        hook::hook_info(format_args!("server listen endpoint={endpoint}"));
        let _ = tx.send(AppEvent::Nmk(RuntimeEvent::SocketReady));
        loop {
            let (mut stream, _) = listener.accept().await?;
            if !hook::peer_is_same_user(&stream) {
                hook::hook_info(format_args!("server rejected connection from another uid"));
                continue;
            }
            hook::hook_info(format_args!(
                "server accepted connection endpoint={endpoint}"
            ));
            let tx = tx.clone();
            let repaint_ctx = repaint_ctx.clone();

            crate::task::spawn(async move {
                let mut len = [0_u8; 4];
                if let Err(error) = stream.read_exact(&mut len).await {
                    hook::hook_info(format_args!("server read length failed error={error}"));
                    return;
                }
                let len = u32::from_be_bytes(len) as usize;
                if len > hook::MAX_HOOK_PAYLOAD_LEN {
                    hook::hook_info(format_args!("server rejected payload len={len}"));
                    return;
                }
                let mut payload = vec![0_u8; len];
                if let Err(error) = stream.read_exact(&mut payload).await {
                    hook::hook_info(format_args!(
                        "server read payload failed len={len} error={error}"
                    ));
                    return;
                }
                match hook::parse_hook_payload(&payload) {
                    Ok(event) if event.key == crate::nmk_socket::KEY => {
                        crate::nmk_socket::serve(stream, &event.data, |request, reply| {
                            if tx
                                .send(AppEvent::Nmk(RuntimeEvent::Request(request, reply)))
                                .is_err()
                            {
                                return false;
                            }
                            repaint_ctx.request_repaint();
                            true
                        })
                        .await;
                    }
                    Ok(event) if event.key == crate::nmk_overview::request::KEY => {
                        crate::nmk_overview::request::serve(
                            stream,
                            &event.data,
                            |request, reply| {
                                let event = if request.markdown {
                                    OverviewEvent::Markdown {
                                        workspace: request.workspace,
                                        reply,
                                    }
                                } else {
                                    OverviewEvent::Open {
                                        workspace: request.workspace,
                                        panel: request.panel.unwrap_or_else(|| {
                                            crate::nmk_overview::DEFAULT_PANEL.to_owned()
                                        }),
                                        reply: Some(reply),
                                    }
                                };
                                if tx.send(AppEvent::NmkOverview(event)).is_err() {
                                    return false;
                                }
                                repaint_ctx.request_repaint();
                                true
                            },
                        )
                        .await;
                    }
                    Ok(event) if event.key == crate::lease_cli::KEY => {
                        crate::lease_cli::serve(stream, &event.data, |request, reply| {
                            let event = crate::workspace::nmk::LeaseEvent::Request(request, reply);
                            if tx
                                .send(AppEvent::Nmk(RuntimeEvent::Lease(Box::new(event))))
                                .is_err()
                            {
                                return false;
                            }
                            repaint_ctx.request_repaint();
                            true
                        })
                        .await;
                    }
                    Ok(event) if event.key == crate::panel::client::PANEL_KEY => {
                        // 面板长连接：之后连续读取帧，按批投递。
                        serve_panel_stream(stream, &event.data, tx).await;
                    }
                    Ok(event) => {
                        hook::hook_info(format_args!(
                            "server parsed key={} data={}",
                            event.key, event.data
                        ));
                        match tx.send(AppEvent::ExternalHook(event)) {
                            Ok(()) => repaint_ctx.request_repaint(),
                            Err(error) => {
                                hook::hook_info(format_args!(
                                    "server enqueue failed error={error}"
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        hook::hook_info(format_args!("server parse failed error={error:#}"));
                    }
                }
            });
        }
    }

    #[cfg(windows)]
    {
        use tokio::io::AsyncReadExt;
        use tokio::net::windows::named_pipe::ServerOptions;

        let endpoint = hook::app_hook_endpoint();
        hook::hook_info(format_args!("server listen endpoint={endpoint}"));
        loop {
            let mut pipe = ServerOptions::new().create(&endpoint)?;
            pipe.connect().await?;
            hook::hook_info(format_args!(
                "server accepted connection endpoint={endpoint}"
            ));
            let tx = tx.clone();
            let repaint_ctx = repaint_ctx.clone();

            crate::task::spawn(async move {
                let mut len = [0_u8; 4];
                if let Err(error) = pipe.read_exact(&mut len).await {
                    hook::hook_info(format_args!("server read length failed error={error}"));
                    return;
                }
                let len = u32::from_be_bytes(len) as usize;
                if len > hook::MAX_HOOK_PAYLOAD_LEN {
                    hook::hook_info(format_args!("server rejected payload len={len}"));
                    return;
                }
                let mut payload = vec![0_u8; len];
                if let Err(error) = pipe.read_exact(&mut payload).await {
                    hook::hook_info(format_args!(
                        "server read payload failed len={len} error={error}"
                    ));
                    return;
                }
                match hook::parse_hook_payload(&payload) {
                    Ok(event) => {
                        hook::hook_info(format_args!(
                            "server parsed key={} data={}",
                            event.key, event.data
                        ));
                        match tx.send(AppEvent::ExternalHook(event)) {
                            Ok(()) => repaint_ctx.request_repaint(),
                            Err(error) => {
                                hook::hook_info(format_args!(
                                    "server enqueue failed error={error}"
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        hook::hook_info(format_args!("server parse failed error={error:#}"));
                    }
                }
            });
        }
    }

    #[allow(unreachable_code)]
    Ok(())
}

/// 单批最多合并的帧数：防止一个快速生产者独占一个事件。
#[cfg(unix)]
pub const PANEL_BATCH_MAX_FRAMES: usize = 256;

/// app 应用完事件后交回回执的最长等待：客户端只等 ~2 s，超过后没人读了。
#[cfg(unix)]
pub const PANEL_ACK_WAIT: Duration = Duration::from_secs(3);

/// 面板长连接：hello 之后连续读取长度前缀帧，同一批已到达的帧合并成一个 `AppEvent::Panel`。
/// 事件在这里（后台）完成 JSON 与协议解析，drain 只做合并。
///
/// hello 请求回执（`ack: true`，单次命令）时：立即写回 hello 回执行；读到 EOF 后随
/// `Disconnected` 附上回执通道，等 app 在 drain 里应用完事件交回结果（不阻塞 UI 线程），
/// 再把每个事件一行写回连接。
#[cfg(unix)]
pub async fn serve_panel_stream(stream: tokio::net::UnixStream, hello: &str, tx: AppEventSender) {
    let (read, write) = stream.into_split();
    serve_panel_connection(read, write, hello, tx, PANEL_ACK_WAIT).await;
}

/// [`serve_panel_stream`] 的传输无关部分（便于测试）。
#[cfg(unix)]
pub async fn serve_panel_connection<R, W>(
    read: R,
    mut write: W,
    hello: &str,
    tx: AppEventSender,
    ack_wait: Duration,
) where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    use crate::panel::ack::{self, AckSender};
    use crate::panel::client::PanelHello;
    use crate::panel::host::PanelAppEvent;
    use std::sync::atomic::AtomicU64;
    use tokio::io::AsyncWriteExt;

    static NEXT_CONN: AtomicU64 = AtomicU64::new(1);
    let Some(hello) = serde_json::from_str::<serde_json::Value>(hello)
        .ok()
        .as_ref()
        .and_then(PanelHello::from_value)
    else {
        hook::hook_info(format_args!("panel stream rejected invalid hello"));
        return;
    };
    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let wants_ack = hello.ack;
    if tx
        .send(AppEvent::Panel(PanelAppEvent::Connected { conn, hello }))
        .is_err()
    {
        return;
    }
    if wants_ack {
        let line = format!("{}\n", ack::HELLO_ACK_LINE);
        if write.write_all(line.as_bytes()).await.is_err() {
            hook::hook_info(format_args!("panel stream hello ack write failed"));
        }
    }
    let send = |event| tx.send(AppEvent::Panel(event)).is_ok();
    let Some(clean) = pump_panel_frames(read, conn, send).await else {
        return;
    };
    let (ack, reply) = if wants_ack {
        let (sender, receiver) = AckSender::channel();
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    };
    let _ = tx.send(AppEvent::Panel(PanelAppEvent::Disconnected {
        conn,
        clean,
        ack,
    }));
    let Some(reply) = reply else {
        return;
    };
    match tokio::time::timeout(ack_wait, reply).await {
        Ok(Ok(report)) => {
            let _ = write.write_all(ack::encode_acks(&report).as_bytes()).await;
            let _ = write.flush().await;
        }
        Ok(Err(_)) => hook::hook_info(format_args!("panel stream ack dropped conn={conn}")),
        Err(_) => hook::hook_info(format_args!("panel stream ack timed out conn={conn}")),
    }
    let _ = write.shutdown().await;
}

/// 面板帧循环（与传输无关，便于测试）：按批投递 `Batch`。返回是否收到 bye；`send` 失败
/// （app 已退出）时返回 `None`。读错误或超长帧结束循环，但本批已解析的事件先投递。
#[cfg(unix)]
pub async fn pump_panel_frames<R: tokio::io::AsyncRead + Unpin>(
    stream: R,
    conn: u64,
    mut send: impl FnMut(crate::panel::host::PanelAppEvent) -> bool,
) -> Option<bool> {
    use crate::panel::client::PANEL_KEY;
    use crate::panel::host::PanelAppEvent;
    use crate::panel::protocol;
    use tokio::io::{AsyncReadExt, BufReader};

    let mut reader = BufReader::with_capacity(256 * 1024, stream);
    let mut clean = false;
    let mut closed = false;
    while !closed {
        let mut events = Vec::new();
        let mut frames = 0;
        loop {
            // 第一帧等待；之后只读已经完整缓冲的帧。
            if frames > 0 {
                let buffered = reader.buffer();
                if frames >= PANEL_BATCH_MAX_FRAMES || buffered.len() < 4 {
                    break;
                }
                let len = u32::from_be_bytes([buffered[0], buffered[1], buffered[2], buffered[3]]);
                if buffered.len() < 4 + len as usize {
                    break;
                }
            }
            // 读错误 / 超长帧结束连接，但本批已经解析好的事件先送达。
            let mut len = [0_u8; 4];
            if reader.read_exact(&mut len).await.is_err() {
                closed = true;
                break;
            }
            let len = u32::from_be_bytes(len) as usize;
            if len > hook::MAX_HOOK_PAYLOAD_LEN {
                hook::hook_info(format_args!("panel stream rejected frame len={len}"));
                closed = true;
                break;
            }
            let mut payload = vec![0_u8; len];
            if reader.read_exact(&mut payload).await.is_err() {
                closed = true;
                break;
            }
            frames += 1;
            let Ok(frame) = hook::parse_hook_payload(&payload) else {
                continue;
            };
            if frame.key != PANEL_KEY {
                continue;
            }
            match serde_json::from_str::<serde_json::Value>(&frame.data) {
                Ok(value) if value.get("bye").is_some() => clean = true,
                Ok(serde_json::Value::Array(items)) => {
                    events.extend(items.iter().map(protocol::parse_event));
                }
                Ok(value) => events.push(protocol::parse_event(&value)),
                Err(error) => events.push(Err(protocol::ProtocolError(format!(
                    "invalid panel frame JSON: {error}"
                )))),
            }
        }
        if !events.is_empty() && !send(PanelAppEvent::Batch { conn, events }) {
            return None;
        }
    }
    Some(clean)
}

/// Shared tasks operations for a workspace event loop.
impl WorkspaceController {
    /// 启动 app 级 hook server，接收 Helix 等外部 hook 数据。
    pub fn spawn_external_hook_server(&self) {
        let repaint_ctx = self.port.clone();
        let tx = self.events.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            if let Err(error) = run_external_hook_server(tx, repaint_ctx).await {
                eprintln!("gsdv hook server failed: {error}");
            }
        });
    }
    /// 文件检查发现打开的文档变了：重载没有本地编辑的那份。
    ///
    /// 按打开的文档而不是 `selected_file` 判断：TUI Workflow 视图会改选中项，Dir 预览仍显示原文件。
    /// 例：`README.md` 在外部改写、编辑器干净 -> 后台重读；有未保存修改 -> 保留本地内容。
    pub fn reload_clean_selected_documents(&mut self, dirty_workspaces: &BTreeSet<usize>) {
        for index in dirty_workspaces {
            let Some(slot) = self.workspace.slots.get(*index) else {
                continue;
            };
            let document = &slot.document;
            let Some(path) = document.path.clone() else {
                continue;
            };
            if document.is_dirty() || document.loading_path.is_some() {
                continue;
            }
            // 当前文档路径没变，常规 ensure 不会重读：直接派发加载。
            let absolute = resolve_workspace_path(&slot.data.path, &path);
            let markdown_outline_collapsed = slot.data.markdown_outline_collapsed;
            let ws = slot.id;
            self.push_effect(Effect::LoadDocument {
                ws,
                path,
                absolute,
                collapsed: markdown_outline_collapsed,
            });
        }
        self.request_app_repaint();
    }
    /// Dispatches outline refreshes whose workspace roots emitted filesystem events.
    pub fn spawn_outline_refresh_tasks(&mut self, dirty_workspaces: BTreeSet<usize>) {
        for index in dirty_workspaces {
            let Some(slot) = self.workspace.slots.get_mut(index) else {
                continue;
            };
            if slot.outline_refresh != RefreshState::Idle {
                slot.outline_refresh = RefreshState::RunningAgain;
                continue;
            }
            slot.outline_refresh = RefreshState::Running;
            let ws = slot.id;
            let workspace = &slot.data;
            let workspace_path = workspace.path.clone();
            let attached_outline_dirs = workspace.attached_outline_dirs.clone();
            let selected_file = workspace.selected_file.clone();
            let outline = workspace.outline.clone();
            let tx = self.events.clone();
            let repaint_ctx = self.port.clone();

            crate::task::spawn_on(&self.workspace.background_runtime, async move {
                let result = crate::task::spawn_blocking(move || {
                    data::refresh_workspace_outline_parts(
                        &workspace_path,
                        &attached_outline_dirs,
                        &outline,
                        selected_file,
                    )
                })
                .await;
                if let Ok((workspace_path, outline, selected_file)) = result {
                    let _ = tx.send(AppEvent::WorkspaceOutlineRefreshed {
                        ws,
                        workspace_path,
                        outline,
                        selected_file,
                    });
                }
                repaint_ctx.request_repaint();
            });
        }
    }
    /// 保存 memo 编辑器请求的 memo 修改。
    pub fn process_pending_memo_saves(&mut self) {
        for index in 0..self.workspace.slots.len() {
            let slot = &mut self.workspace.slots[index];
            if !std::mem::take(&mut slot.memo_save_pending) {
                continue;
            }
            let (path, memo) = (slot.data.path.clone(), slot.data.memo.clone());
            self.spawn_memo_save_task(index, path, memo);
        }
    }
    /// 后台规范化并加载待添加的 workspace。
    pub fn spawn_workspace_add_task(
        &self,
        path: PathBuf,
        agent_kind: AgentKind,
        existing_paths: Vec<(WorkspaceId, PathBuf)>,
    ) {
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || {
                let path = path.canonicalize().unwrap_or(path);
                if let Some((ws, existing_path)) =
                    existing_paths.into_iter().find(|(_, existing_path)| {
                        existing_path
                            .canonicalize()
                            .unwrap_or_else(|_| existing_path.clone())
                            == path
                    })
                {
                    return WorkspaceAddTaskResult::Existing {
                        ws,
                        path: existing_path,
                    };
                }
                WorkspaceAddTaskResult::New {
                    workspace: Box::new(data::new_workspace(path, agent_kind)),
                }
            })
            .await
            .map_err(|error| error.to_string());
            let _ = tx.send(AppEvent::WorkspaceAddPrepared { result });
            repaint_ctx.request_repaint();
        });
    }
    /// 后台规范化并加载本地 workspace 切换目录结果。
    ///
    /// 适用场景：右键 workspace rail 切换当前槽位的 root。
    /// 例：`/repo/a -> /repo/b` 会生成新 root 的目录派生状态。
    pub fn spawn_workspace_directory_change_task(
        &self,
        ws: WorkspaceId,
        old_path: PathBuf,
        new_path: PathBuf,
        agent_kind: AgentKind,
        existing_paths: Vec<(WorkspaceId, PathBuf)>,
    ) {
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || {
                let canonical_new = new_path.canonicalize().unwrap_or(new_path);
                let canonical_old = old_path.canonicalize().unwrap_or_else(|_| old_path.clone());
                if canonical_new == canonical_old {
                    return WorkspaceDirectoryChangeTaskResult::Unchanged { ws, old_path };
                }
                if let Some((existing_ws, existing_path)) =
                    existing_paths.into_iter().find(|(_, existing_path)| {
                        existing_path
                            .canonicalize()
                            .unwrap_or_else(|_| existing_path.clone())
                            == canonical_new
                    })
                {
                    return WorkspaceDirectoryChangeTaskResult::Existing {
                        ws: existing_ws,
                        path: existing_path,
                    };
                }
                WorkspaceDirectoryChangeTaskResult::Changed {
                    ws,
                    old_path,
                    directory: Box::new(data::new_workspace(canonical_new, agent_kind)),
                }
            })
            .await
            .map_err(|error| error.to_string());
            let _ = tx.send(AppEvent::WorkspaceDirectoryChangePrepared { result });
            repaint_ctx.request_repaint();
        });
    }
    /// Markdown 文件里 `file=` 引用的解析起点（文件路径 + 最深的 workspace 根）。只比较路径、不做 IO，
    /// 规范化与越界检查在后台解析时做。
    ///
    /// 示例：`/ws/docs/a.md`、workspace `/ws` -> `Origin { file: /ws/docs/a.md, workspace: Some(/ws) }`；
    /// 没有磁盘路径 -> `None`。
    pub fn markdown_origin(
        &self,
        file: Option<&std::path::Path>,
    ) -> Option<termchart::source::Origin> {
        crate::chart_block::chart_origin(
            file,
            self.workspace
                .slots
                .iter()
                .map(|slot| &slot.data)
                .map(|workspace| workspace.path.as_path()),
        )
    }
    /// Dispatches memo persistence away from the egui update path.
    pub fn spawn_memo_save_task(&self, index: usize, workspace_path: PathBuf, memo: String) {
        let ws = self.workspace.slots[index].id;
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let error = async {
                let path = data::workspace_memo_path(&workspace_path)?;
                if let Some(parent) = path.parent()
                    && let Err(error) = tokio::fs::create_dir_all(parent).await
                {
                    return Some(error.to_string());
                }
                tokio::fs::write(path, memo)
                    .await
                    .err()
                    .map(|error| error.to_string())
            }
            .await;
            let _ = tx.send(AppEvent::MemoSaved { ws, error });
            repaint_ctx.request_repaint();
        });
    }
    /// Dispatches Markdown file saving away from update.
    pub fn spawn_document_save_task(
        &self,
        index: usize,
        workspace_root: PathBuf,
        path: PathBuf,
        absolute: PathBuf,
        previous_text: String,
        text: String,
    ) {
        let ws = self.workspace.slots[index].id;
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = tokio::fs::write(&absolute, text.as_bytes())
                .await
                .map_err(|error| format!("Failed to save {}: {error}", absolute.display()));
            let diff_history_error = if result.is_ok() {
                save_markdown_diff_history(&workspace_root, &path, &absolute, &previous_text, &text)
                    .await
                    .err()
            } else {
                None
            };
            let _ = tx.send(AppEvent::DocumentSaved {
                ws,
                path,
                text,
                result,
                diff_history_error,
            });
            repaint_ctx.request_repaint();
        });
    }
    /// 将关闭 workspace 的 sidecar 删除派发到后台。
    pub fn spawn_workspace_close_sidecar_delete_task(
        &self,
        ws: WorkspaceId,
        workspace_path: PathBuf,
    ) {
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || {
                delete_workspace_close_sidecars(&workspace_path)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::WorkspaceCloseSidecarsDeleted { ws, result });
            repaint_ctx.request_repaint();
        });
    }
    /// Dispatches terminal host creation away from render paths.
    pub fn spawn_terminal_host_task(
        &mut self,
        key: TerminalSpawnKey,
        mut workspace: TerminalWorkspaceMetadata,
    ) {
        // NMK agents start through their provider runtime when opened. Route restores and
        // deferred work must not start a hidden legacy Agent for this workspace.
        let Some(slot) = self
            .workspace
            .slots
            .iter_mut()
            .find(|slot| slot.id == key.ws)
        else {
            return;
        };
        if key.kind == TerminalSurfaceKind::Agent
            && slot.data.nmk.mode == crate::nmk_model::WorkspaceMode::Nmk
        {
            return;
        }
        if !slot.terminal_spawns.insert(key.clone()) {
            return;
        }
        // From here on only this process's hook reports count for the slot.
        if key.kind == TerminalSurfaceKind::Agent {
            let host_slot = slot
                .terminals
                .agents
                .entry(key.agent_slot.clone())
                .or_default();
            workspace.launch_id = Some(host_slot.begin_launch());
        }
        let agent_launch = self.workspace.agent_launch.clone();
        let network_settings = self.workspace.network_settings.clone();
        let spawn_ctx = self.port.clone();
        let repaint_ctx = self.port.clone();

        let theme_mode = self.workspace.theme_mode;
        let terminal_runtime_handle = self.workspace.background_runtime.handle().clone();
        let terminal_event_sink = self.terminal_runtime_event_sink();
        let tx = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || {
                WorkspaceTerminalHost::spawn(
                    Arc::new(move || spawn_ctx.request_repaint()),
                    &workspace,
                    key.kind,
                    &agent_launch,
                    &network_settings,
                    theme_mode,
                    terminal_runtime_handle,
                    terminal_event_sink,
                )
                .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::TerminalHostSpawned { key, result });
            repaint_ctx.request_repaint();
        });
    }
    /// Applies a completed terminal host creation result.
    pub fn apply_terminal_spawn_result(
        &mut self,
        key: TerminalSpawnKey,
        result: Result<WorkspaceTerminalHost, String>,
    ) {
        let Some(slot) = self
            .workspace
            .slots
            .iter_mut()
            .find(|slot| slot.id == key.ws)
        else {
            return;
        };
        if key.kind == TerminalSurfaceKind::Agent && slot.data.path != key.workspace_path {
            return;
        }
        let hosts = &mut slot.terminals;
        match result {
            Ok(host) => match key.kind {
                TerminalSurfaceKind::Agent => {
                    let slot = hosts.agents.entry(key.agent_slot).or_default();
                    if slot.manually_stopped {
                        return;
                    }
                    // A restart or reconfigure after this spawn began reset the slot: drop the
                    // stale process, and the next ensure starts one with the current settings.
                    if !slot.accepts_launch(host.launch_id.as_deref().unwrap_or("")) {
                        return;
                    }
                    slot.host = Some(host);
                    slot.error = None;
                }
                TerminalSurfaceKind::Workspace => {
                    hosts.workspace = Some(host);
                    hosts.workspace_error = None;
                }
                TerminalSurfaceKind::Helix => {
                    hosts.helix = Some(host);
                    hosts.helix_error = None;
                }
            },
            Err(error) => match key.kind {
                TerminalSurfaceKind::Agent => {
                    let slot = hosts.agents.entry(key.agent_slot).or_default();
                    if !slot.manually_stopped {
                        slot.error = Some(error);
                    }
                }
                TerminalSurfaceKind::Workspace => hosts.workspace_error = Some(error),
                TerminalSurfaceKind::Helix => hosts.helix_error = Some(error),
            },
        }
    }
    /// Dispatches Helix terminal creation away from render paths.
    pub fn spawn_helix_host_task(
        &mut self,
        key: TerminalSpawnKey,
        workspace: TerminalWorkspaceMetadata,
        spec: HelixLaunchSpec,
    ) {
        let Some(slot) = self
            .workspace
            .slots
            .iter_mut()
            .find(|slot| slot.id == key.ws)
        else {
            return;
        };
        if !slot.terminal_spawns.insert(key.clone()) {
            return;
        }
        let network_settings = self.workspace.network_settings.clone();
        let spawn_ctx = self.port.clone();
        let repaint_ctx = self.port.clone();

        let theme_mode = self.workspace.theme_mode;
        let terminal_runtime_handle = self.workspace.background_runtime.handle().clone();
        let terminal_event_sink = self.terminal_runtime_event_sink();
        let tx = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || {
                WorkspaceTerminalHost::spawn_helix(
                    Arc::new(move || spawn_ctx.request_repaint()),
                    &workspace,
                    spec,
                    &network_settings,
                    theme_mode,
                    terminal_runtime_handle,
                    terminal_event_sink,
                )
                .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::TerminalHostSpawned { key, result });
            repaint_ctx.request_repaint();
        });
    }
    /// 创建 terminal runtime 向唯一 AppEvent 队列投递事件的出口。
    pub fn terminal_runtime_event_sink(&self) -> TerminalRuntimeEventSink {
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        Arc::new(move |event| {
            crate::perf_log::count(terminal_runtime_sink_event_label(event.kind));
            let _ = tx.send(AppEvent::TerminalRuntime(event));
            repaint_ctx.request_repaint();
        })
    }
    /// 后台构建终端文件点击需要的 Helix 启动参数。
    pub fn spawn_terminal_file_helix_spec_task(
        &self,
        workspace_index: usize,
        workspace_dir: PathBuf,
        file: PathBuf,
        line: usize,
        helix_work_dir: Option<PathBuf>,
    ) {
        let Some(ws) = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| slot.id)
        else {
            return;
        };
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let spec = crate::task::spawn_blocking(move || HelixLaunchSpec {
                // 触发条件：Agent 输出文件被点击且配置了 Code work-dir。
                // 不能只使用文件所在仓库：用户可能需要从指定目录加载编辑器上下文。
                // 防止回归：未配置时保留原有仓库根目录回退行为。
                workdir: helix_work_dir
                    .filter(|path| path.is_dir())
                    .unwrap_or_else(|| terminal_file_helix_workdir(&workspace_dir, &file)),
                file: Some(file),
                line: Some(line),
            })
            .await;
            if let Ok(spec) = spec {
                let _ = tx.send(AppEvent::TerminalFileHelixSpecBuilt { ws, spec });
            }
            repaint_ctx.request_repaint();
        });
    }
    /// 后台分类终端路径点击，避免 render 路径读取文件 metadata。
    pub fn spawn_terminal_output_path_classify_task(
        &self,
        workspace_index: usize,
        click: TerminalFileLineClick,
        helix_work_dir: Option<PathBuf>,
    ) {
        let Some(ws) = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| slot.id)
        else {
            return;
        };
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let click =
                crate::task::spawn_blocking(move || classify_terminal_output_path_click(click))
                    .await;
            if let Ok(Some(click)) = click {
                let _ = tx.send(AppEvent::TerminalOutputPathClassified {
                    ws,
                    click,
                    helix_work_dir,
                    origin: TerminalOutputClickOrigin::Gui,
                });
            }
            repaint_ctx.request_repaint();
        });
    }
    /// 后台解析并分类 TUI Agent 输出里的相对路径点击。
    ///
    /// 适用场景：TUI 点击 `src/main.rs:12`。示例：Agent 根目录 -> 绝对文件目标。
    pub fn spawn_tui_terminal_output_path_classify_task(
        &self,
        workspace_index: usize,
        click: TerminalFileLineClick,
        helix_work_dir: Option<PathBuf>,
        workspace: TerminalWorkspaceMetadata,
    ) {
        let Some(ws) = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| slot.id)
        else {
            return;
        };
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let click = crate::task::spawn_blocking(move || {
                classify_tui_terminal_output_path_click(click, workspace)
            })
            .await;
            if let Ok(Some(click)) = click {
                let _ = tx.send(AppEvent::TerminalOutputPathClassified {
                    ws,
                    click,
                    helix_work_dir,
                    origin: TerminalOutputClickOrigin::Tui,
                });
            }
            repaint_ctx.request_repaint();
        });
    }
    /// Dispatches `hx` availability detection away from event handling.
    pub fn spawn_helix_binary_check_task(&mut self, request: HelixOpenRequest) {
        self.pending_helix_open_request = Some(request);
        if self.helix_binary_check_in_flight {
            return;
        }
        self.helix_binary_check_in_flight = true;
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let available = crate::task::spawn_blocking(|| {
                Command::new("hx")
                    .arg("--version")
                    .output()
                    .is_ok_and(|output| output.status.success())
            })
            .await
            .unwrap_or(false);
            let _ = tx.send(AppEvent::HelixBinaryChecked { available });
            repaint_ctx.request_repaint();
        });
    }
    /// Dispatches file-manager reveal command away from event handling.
    pub fn spawn_reveal_path_task(&self, absolute: PathBuf) {
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || reveal_path_command(&absolute))
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::RevealPathFinished { result });
            repaint_ctx.request_repaint();
        });
    }
}
