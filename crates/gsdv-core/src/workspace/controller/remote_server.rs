use super::*;
/// Shared remote server operations for a workspace event loop.
impl WorkspaceController {
    /// Restarts the embedded remote server listener from current runtime settings.
    pub fn restart_remote_server(&mut self, announce_stopped: bool) {
        self.remote_server_generation = self.remote_server_generation.wrapping_add(1);
        let generation = self.remote_server_generation;
        let settings = self.runtime_settings.remote_server_settings();
        let stopped_task = self.remote_server_task.take();
        let had_task = stopped_task.is_some();
        if let Some(task) = stopped_task {
            task.abort();
        }
        if !settings.enabled {
            if announce_stopped && had_task {
                self.push_toast(
                    i18n::text(self.app_language, "Remote server stopped"),
                    ToastLevel::Warning,
                );
            }
            return;
        }
        self.remote_server_task = Some(spawn_remote_server_listener(
            Arc::clone(&self.workspace.background_runtime),
            RemoteSender(Arc::new({
                let tx = self.events.clone();
                let wake = self.port.clone();
                move |event| {
                    let event = match event {
                        RemoteEvent::ServerStarted {
                            generation,
                            address,
                        } => AppEvent::RemoteServerStarted {
                            generation,
                            address,
                        },
                        RemoteEvent::ServerFailed { generation, error } => {
                            AppEvent::RemoteServerFailed { generation, error }
                        }
                        RemoteEvent::ApiRequest(request) => AppEvent::RemoteApiRequest(request),
                        RemoteEvent::AgentOutputClosed { target, session_id } => {
                            AppEvent::RemoteAgentOutputClosed { target, session_id }
                        }
                    };
                    tx.send(event).map_err(|_| ())?;
                    wake.request_repaint();
                    Ok(())
                }
            })),
            self.port.clipboard.clone(),
            generation,
            settings,
        ));
    }
    /// Applies a remote server listener success event to visible UI state.
    pub fn apply_remote_server_started(&mut self, generation: u64, address: String) {
        if generation != self.remote_server_generation {
            return;
        }
        self.push_toast(
            i18n::text_with_arg(
                self.app_language,
                "Remote server listening on {address}",
                "{address}",
                address,
            ),
            ToastLevel::Success,
        );
    }
    /// Applies a remote server listener failure event to visible UI state.
    pub fn apply_remote_server_failed(&mut self, generation: u64, error: String) {
        if generation != self.remote_server_generation {
            return;
        }
        self.remote_server_task = None;
        self.push_toast(
            i18n::text_with_arg(
                self.app_language,
                "Remote server failed: {error}",
                "{error}",
                error,
            ),
            ToastLevel::Error,
        );
    }
    /// 处理 remote HTTP API 通过 AppEvent 投递的请求。
    pub fn handle_remote_api_envelope(&mut self, envelope: RemoteApiEnvelope) {
        let result = self.handle_remote_api_request(envelope.request);
        let _ = envelope.reply.send(result);
    }
    /// 在 GUI 主线程处理一个 remote API 请求。
    pub fn handle_remote_api_request(&mut self, request: RemoteApiRequest) -> RemoteApiResult {
        match request {
            RemoteApiRequest::Workspace => {
                RemoteApiResult::Ok(RemoteApiPayload::Workspace(self.web_workspace_response()))
            }
            RemoteApiRequest::SpotlightRankMode(input) => {
                self.set_spotlight_rank_mode(input.enabled);
                RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
            }
            RemoteApiRequest::AgentInput(input) => self.handle_remote_agent_input(input),
            RemoteApiRequest::AgentEsc(target) => {
                self.handle_remote_agent_bytes(target, &[0x03], false)
            }
            RemoteApiRequest::AgentImage(input) => self.handle_remote_agent_image(input),
            RemoteApiRequest::AgentOutputSubscribe(target) => {
                self.handle_remote_agent_output_subscribe(target)
            }
            RemoteApiRequest::AgentSessionSubscribe(target) => {
                self.handle_remote_agent_session_subscribe(target)
            }
            RemoteApiRequest::AgentResize(input) => self.handle_remote_agent_resize(input),
            RemoteApiRequest::AgentScroll(input) => self.handle_remote_agent_scroll(input),
            RemoteApiRequest::AgentKey(input) => self.handle_remote_agent_key(input),
        }
    }
    /// 构造 Remote Web 的 workspace 元数据响应。
    pub fn web_workspace_response(&self) -> WebWorkspaceResponse {
        WebWorkspaceResponse {
            language: self.app_language,
            spotlight_rank_mode: self.spotlight_rank_mode,
            workspaces: self
                .workspace
                .slots
                .iter()
                .map(|slot| &slot.data)
                .enumerate()
                .map(|(workspace_index, workspace)| {
                    web_workspace_from_view_data(
                        workspace,
                        self.workspace
                            .slots
                            .get(workspace_index)
                            .map(|slot| &slot.terminals),
                        &self.spotlight_agents,
                        &self.spotlight_stopped_order,
                    )
                })
                .collect(),
        }
    }
    /// 处理 remote agent 文本输入。
    pub fn handle_remote_agent_input(&mut self, input: RemoteAgentInput) -> RemoteApiResult {
        if input.text.trim().is_empty() {
            return RemoteApiResult::Err(remote_bad_request(
                "invalid_request",
                "text must not be empty",
            ));
        }
        let target = RemoteAgentTarget {
            workspace_id: input.workspace_id,
            row_index: input.row_index,
            col_index: input.col_index,
            agent_id: input.agent_id,
        };
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(workspace_index, &slot_id);
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        if !host.ready_for_remote_input() {
            return RemoteApiResult::Err(remote_agent_starting());
        }
        if let Err(error) = host.submit_remote_text(&input.text) {
            return RemoteApiResult::Err(remote_internal_error(&error));
        }
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }
    /// Deliver a remote image to an Agent through the frontend clipboard, then its paste key.
    ///
    /// A desktop copies decoded pixels (port `copy_image`), so the clipboard holds the image
    /// before the paste key is written; a terminal frontend has its system clipboard already set.
    /// Example: `Decoded("ws1/main", 800x600)` on the desktop -> clipboard image, Ctrl+V, submit.
    pub fn handle_remote_agent_image(&mut self, input: RemoteAgentImage) -> RemoteApiResult {
        let copy_image = self.port.copy_image.clone();
        match (input, copy_image) {
            (RemoteAgentImage::Decoded(target, image), Some(copy_image)) => {
                let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
                    return RemoteApiResult::Err(remote_not_found());
                };
                self.ensure_agent_terminal_host(workspace_index, &slot_id);
                // Clipboard first, then the paste key below, so the agent reads the new image.
                copy_image(&image);
                let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
                    if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                        return RemoteApiResult::Err(remote_agent_starting());
                    }
                    return RemoteApiResult::Err(remote_not_found());
                };
                // 触发条件：remote API 已把图片写入系统剪贴板，需要通知 Agent TUI。
                // 不能走文本 bracketed paste：图片 attachment 不是 PTY 文本。
                // 防止回归：HTTP 返回成功但 Agent composer 没有收到图片。
                host.write_bytes(REMOTE_AGENT_IMAGE_PASTE_BYTES);
                host.submit_current_input();
                RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
            }
            (RemoteAgentImage::Paste(target, paste), None) => {
                let bytes = if paste {
                    REMOTE_AGENT_IMAGE_PASTE_BYTES
                } else {
                    &[]
                };
                self.handle_remote_agent_bytes(target, bytes, paste)
            }
            (RemoteAgentImage::Decoded(..), None) => {
                RemoteApiResult::Err(remote_bad_request("image", "expected terminal clipboard"))
            }
            (RemoteAgentImage::Paste(..), Some(_)) => {
                RemoteApiResult::Err(remote_bad_request("image", "expected desktop image"))
            }
        }
    }
    /// 处理 remote agent 原始控制字节输入。
    pub fn handle_remote_agent_bytes(
        &mut self,
        target: RemoteAgentTarget,
        bytes: &[u8],
        submit: bool,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(workspace_index, &slot_id);
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        if !bytes.is_empty() {
            host.write_bytes(bytes);
        }
        if submit {
            host.submit_current_input();
        }
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }
    /// 处理 remote agent 输出订阅请求。
    pub fn handle_remote_agent_output_subscribe(
        &mut self,
        target: RemoteAgentTarget,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(workspace_index, &slot_id);
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        let Some(remote_session) = host.begin_remote_output_session() else {
            return RemoteApiResult::Err(remote_agent_already_connected());
        };
        let source = host.remote_output_source();
        let (snapshot, state) = source.snapshot();
        RemoteApiResult::Ok(RemoteApiPayload::AgentOutputSubscription(Box::new(
            RemoteAgentOutputSubscription {
                session_id: remote_session.session_id,
                disconnect_rx: remote_session.disconnect_rx,
                source,
                snapshot,
                state,
            },
        )))
    }
    /// Creates a lightweight session-file subscription descriptor for one Agent.
    ///
    /// Example: Codex Agent -> Agent-change receiver without cloning terminal rows.
    pub fn handle_remote_agent_session_subscribe(
        &mut self,
        target: RemoteAgentTarget,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(workspace_index, &slot_id);
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        RemoteApiResult::Ok(RemoteApiPayload::AgentSessionSubscription(
            SessionStreamDescriptor {
                stream_key: format!("{}:{}", target.workspace_id, target.agent_id),
                source: host.session_source(),
            },
        ))
    }
    /// 在 AppEvent drain 中处理当前 Web 会话的交互式终端滚轮。
    /// 例：lines=3 -> 复用桌面终端上滚三行的处理。
    pub fn handle_remote_agent_scroll(&mut self, input: RemoteAgentScroll) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&input.target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        host.scroll_remote(input.session_id, input.lines, input.col.zip(input.row));
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }
    /// Handles one key from the currently owning Web terminal session.
    ///
    /// Example: `up` -> current Agent PTY receives CSI A.
    pub fn handle_remote_agent_key(&mut self, input: RemoteAgentKey) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&input.target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        if let Some(session_id) = input.session_id {
            host.send_remote_key(session_id, input.key);
        } else {
            host.send_remote_key_direct(input.key);
        }
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }
    /// 处理 remote agent terminal resize。
    pub fn handle_remote_agent_resize(&mut self, input: RemoteAgentResize) -> RemoteApiResult {
        if input.cols == 0
            || input.rows == 0
            || input.cols > REMOTE_AGENT_RESIZE_MAX_COLS
            || input.rows > REMOTE_AGENT_RESIZE_MAX_ROWS
        {
            return RemoteApiResult::Err(remote_bad_request(
                "invalid_terminal_size",
                "terminal size is outside supported remote bounds",
            ));
        }

        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&input.target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(workspace_index, &slot_id);
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        host.resize_remote_grid(input.cols, input.rows);
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }
    /// 查找 remote agent 目标对应的 workspace index 和 agent slot。
    pub fn remote_agent_slot(&self, target: &RemoteAgentTarget) -> Option<(usize, AgentSlotId)> {
        if target.workspace_id.trim().is_empty() || target.agent_id.trim().is_empty() {
            return None;
        }
        self.workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .find_map(|(workspace_index, workspace)| {
                let workspace_id = data::workspace_store_key(&workspace.path);
                if workspace_id != target.workspace_id {
                    return None;
                }
                let column = workspace
                    .agent_rows
                    .get(target.row_index)?
                    .columns
                    .get(target.col_index)?;
                remote_column_agent_slot(workspace, column, &target.agent_id)
                    .map(|slot| (workspace_index, slot))
            })
    }
    /// 返回指定 Agent slot 已就绪的 terminal host。
    pub fn remote_agent_host_mut(
        &mut self,
        workspace_index: usize,
        slot_id: &AgentSlotId,
    ) -> Option<&mut WorkspaceTerminalHost> {
        self.workspace
            .slots
            .get_mut(workspace_index)
            .map(|slot| &mut slot.terminals)?
            .agents
            .get_mut(slot_id)?
            .host
            .as_mut()
    }
    /// 判断 remote 请求目标 agent 是否正在后台创建 terminal host。
    pub fn remote_agent_spawn_pending(
        &self,
        workspace_index: usize,
        slot_id: &AgentSlotId,
    ) -> bool {
        let Some(slot) = self.workspace.slots.get(workspace_index) else {
            return false;
        };
        slot.terminal_spawns.contains(&TerminalSpawnKey {
            ws: slot.id,
            workspace_path: self
                .workspace
                .slots
                .get(workspace_index)
                .map(|slot| &slot.data)
                .map(|workspace| workspace.path.clone())
                .unwrap_or_default(),
            kind: TerminalSurfaceKind::Agent,
            agent_slot: slot_id.clone(),
        })
    }
    /// 清理 remote WebSocket 退出后的 Agent terminal 占用状态。
    pub fn apply_remote_agent_output_closed(&mut self, target: RemoteAgentTarget, session_id: u64) {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return;
        };
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            return;
        };
        host.finish_remote_output_session(session_id);
    }
}
