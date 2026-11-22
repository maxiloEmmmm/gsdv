//! remote server listener 和 HTTP API 接入。
//!
//! HTTP handler 只能解析协议、投递 `AppEvent` 并等待结果；所有影响 GUI
//! 状态或 terminal host 的动作都必须回到 app event drain。

use super::*;
use axum::body::Body;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::MissedTickBehavior;

/// Remote 图片粘贴发送给 terminal TUI 的 Ctrl+V 控制字节。
const REMOTE_AGENT_IMAGE_PASTE_BYTES: &[u8] = &[0x16];
/// Remote agent WebSocket 心跳间隔。
const REMOTE_AGENT_OUTPUT_PING_INTERVAL: Duration = Duration::from_secs(30);
/// Remote agent 输出 WebSocket 合帧间隔，上限约 60 FPS。
const REMOTE_AGENT_OUTPUT_FRAME_INTERVAL: Duration = Duration::from_millis(16);
/// Remote agent WebSocket 允许连续丢失的 pong 次数。
const REMOTE_AGENT_OUTPUT_MAX_MISSED_PONGS: u8 = 2;
/// Remote 请求等待后台 agent terminal 创建的重试次数。
const REMOTE_AGENT_START_RETRY_ATTEMPTS: usize = 80;
/// Remote 请求等待后台 agent terminal 创建的重试间隔。
const REMOTE_AGENT_START_RETRY_INTERVAL: Duration = Duration::from_millis(50);
/// Remote resize 允许的最大 terminal 列数。
const REMOTE_AGENT_RESIZE_MAX_COLS: u16 = 500;
/// Remote resize 允许的最大 terminal 行数。
const REMOTE_AGENT_RESIZE_MAX_ROWS: u16 = 200;
/// 单次滚轮请求最多移动的行数，限制 PTY 输入量。
const REMOTE_AGENT_SCROLL_MAX_LINES: i32 = 50;
/// Workspace metadata refresh cadence while a Web spotlight client is connected.
const WEB_WORKSPACE_STREAM_INTERVAL: Duration = Duration::from_millis(250);

/// 内嵌 remote 前端静态资源。
struct RemoteWebAsset {
    /// HTTP 请求路径。
    path: &'static str,
    /// HTTP Content-Type。
    mime: &'static str,
    /// 编译进二进制的文件内容。
    bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/remote_web_assets.rs"));

/// HTTP handler 共享的 remote API 状态。
#[derive(Clone)]
struct RemoteApiState {
    /// 唯一 AppEvent 队列发送端。
    event_tx: AppEventSender,
    /// 唤醒 egui update 的上下文。
    repaint_ctx: egui::Context,
    /// 合并 remote API 唤醒频率的 repaint 控制器。
    repaint_controller: repaint_gate::RepaintController,
    /// Shared per-Agent session-file actors used by all browser connections.
    session_stream_hub: SessionStreamHub,
}

/// 从 HTTP handler 发往 GUI AppEvent drain 的请求信封。
pub(super) struct RemoteApiEnvelope {
    /// 已解析并完成重 CPU 准备的 remote API 请求。
    request: RemoteApiRequest,
    /// GUI drain 处理完成后回复 HTTP handler 的通道。
    reply: oneshot::Sender<RemoteApiResult>,
}

/// 已解析的 remote API 业务请求。
#[derive(Clone)]
enum RemoteApiRequest {
    /// 读取所有 workspace/agent 元数据。
    Workspace,
    /// Updates the persisted spotlight rank-mode switch.
    SpotlightRankMode(RemoteSpotlightRankMode),
    /// 给目标 agent 提交文本输入。
    AgentInput(RemoteAgentInput),
    /// 给目标 agent 发送中断输入。
    AgentEsc(RemoteAgentTarget),
    /// 给目标 agent 发送剪贴板图片。
    AgentImage(RemoteAgentImage),
    /// 订阅目标 agent terminal 输出。
    AgentOutputSubscribe(RemoteAgentTarget),
    /// Subscribes to Agent-change signals without reading terminal cells.
    AgentSessionSubscribe(RemoteAgentTarget),
    /// 按浏览器视口调整目标 agent terminal grid。
    AgentResize(RemoteAgentResize),
    /// 将 Web 交互式终端滚轮交给目标 agent。
    AgentScroll(RemoteAgentScroll),
    /// Sends one whitelisted key from the owning Web terminal session.
    AgentKey(RemoteAgentKey),
}

/// remote API 调用处理结果。
enum RemoteApiResult {
    /// 请求成功并携带响应数据。
    Ok(RemoteApiPayload),
    /// 请求失败并携带稳定错误。
    Err(RemoteApiError),
}

/// remote API 成功响应数据。
enum RemoteApiPayload {
    /// workspace 元数据响应。
    Workspace(WebWorkspaceResponse),
    /// agent 操作成功响应。
    AgentOk,
    /// agent 输出订阅响应。
    AgentOutputSubscription(Box<RemoteAgentOutputSubscription>),
    /// Lightweight persisted-session stream descriptor.
    AgentSessionSubscription(SessionStreamDescriptor),
}

/// remote API 错误响应。
struct RemoteApiError {
    /// HTTP 状态码。
    status: StatusCode,
    /// 稳定机器可读错误码。
    code: &'static str,
    /// 人类可读错误信息。
    message: String,
}

/// Agent 操作目标位置。
#[derive(Debug, Clone, Deserialize)]
pub(super) struct RemoteAgentTarget {
    /// 对外稳定 workspace id。
    workspace_id: String,
    /// Agent row 数组下标。
    row_index: usize,
    /// Agent column 数组下标。
    col_index: usize,
    /// Agent 运行实例稳定 id。
    agent_id: String,
}

/// Agent 文本输入请求。
#[derive(Debug, Clone, Deserialize)]
struct RemoteAgentInput {
    /// 对外稳定 workspace id。
    workspace_id: String,
    /// Agent row 数组下标。
    row_index: usize,
    /// Agent column 数组下标。
    col_index: usize,
    /// Agent 运行实例稳定 id。
    agent_id: String,
    /// 要提交给 agent 的文本。
    text: String,
}

/// Agent 图片输入请求。
#[derive(Clone)]
struct RemoteAgentImage {
    /// Agent 操作目标。
    target: RemoteAgentTarget,
    /// 已解码成 egui 可复制形态的图片。
    image: egui::ColorImage,
}

/// Agent terminal resize 请求。
#[derive(Debug, Clone)]
struct RemoteAgentResize {
    /// Agent 操作目标。
    target: RemoteAgentTarget,
    /// 目标 terminal 列数。
    cols: u16,
    /// 目标 terminal 行数。
    rows: u16,
}

/// 当前输出会话发起的交互式终端滚轮请求。
#[derive(Debug, Clone)]
struct RemoteAgentScroll {
    /// Agent 操作目标。
    target: RemoteAgentTarget,
    /// 连接绑定的会话 id，用于拒绝已断开的旧请求。
    session_id: u64,
    /// 正数向上，负数向下。
    lines: i32,
    /// 浏览器指针所在的一基 terminal 列；旧客户端可省略。
    col: Option<u16>,
    /// 浏览器指针所在的一基 terminal 行；旧客户端可省略。
    row: Option<u16>,
}

/// One whitelisted key bound to an active remote terminal session.
#[derive(Debug, Clone)]
struct RemoteAgentKey {
    /// Agent operation target.
    target: RemoteAgentTarget,
    /// Owning output WebSocket session id.
    session_id: Option<u64>,
    /// Validated key to write to the PTY.
    key: TerminalRemoteKey,
}

/// Spotlight rank-mode mutation requested by the Web client.
#[derive(Debug, Clone, Deserialize)]
struct RemoteSpotlightRankMode {
    /// Whether spotlight should follow the first Agent after ordering changes.
    enabled: bool,
}

/// Agent 输出 WebSocket query 参数。
#[derive(Debug, Clone, Deserialize)]
struct RemoteAgentOutputQuery {
    /// 对外稳定 workspace id。
    workspace_id: String,
    /// Agent row 数组下标。
    row_index: usize,
    /// Agent column 数组下标。
    col_index: usize,
    /// Agent 运行实例稳定 id。
    agent_id: String,
    /// Browser's current persisted session id for reconnect resume.
    #[serde(default)]
    session_id: String,
    /// Browser's last acknowledged byte offset in that session file.
    #[serde(default)]
    seek: u64,
}

/// Agent 输出 WebSocket 订阅数据。
struct RemoteAgentOutputSubscription {
    /// 本次 remote 连接的独占 session id。
    session_id: u64,
    /// egui 抢占时通知 WebSocket 主动关闭。
    disconnect_rx: tokio::sync::watch::Receiver<bool>,
    /// 可跨任务读取的 terminal 输出源。
    source: TerminalRemoteOutputSource,
    /// 连接成功后立即发送的完整快照。
    snapshot: TerminalRemoteSnapshot,
    /// 后续 append-only 对比状态。
    state: TerminalRemoteOutputState,
}

/// Agent 输出 WebSocket snapshot 消息。
#[derive(Debug, Serialize)]
struct RemoteAgentOutputSnapshotMessage {
    /// 消息类型。
    #[serde(rename = "type")]
    message_type: &'static str,
    /// 连接内递增序号。
    sequence: u64,
    /// 当前 terminal 列数。
    cols: usize,
    /// 当前 terminal 可见网格行数，不含历史 buffer。
    screen_rows: usize,
    /// 当前 terminal buffer 行。
    rows: Vec<crate::gui::terminal_host::TerminalRemoteRow>,
    /// 当前 terminal 光标。
    cursor: crate::gui::terminal_host::TerminalRemoteCursor,
    /// 当前 terminal 默认调色板。
    palette: crate::gui::terminal_host::TerminalRemotePalette,
    /// 是否把滚轮转发给当前 TUI，而不是滚动浏览器历史。
    terminal_scroll: bool,
}

/// Agent 输出 WebSocket append 消息。
#[derive(Debug, Serialize)]
struct RemoteAgentOutputAppendMessage {
    /// 消息类型。
    #[serde(rename = "type")]
    message_type: &'static str,
    /// 连接内递增序号。
    sequence: u64,
    /// 新增底部行。
    rows: Vec<crate::gui::terminal_host::TerminalRemoteRow>,
}

/// Agent 输出 WebSocket 行级 patch 消息。
#[derive(Debug, Serialize)]
struct RemoteAgentOutputPatchMessage {
    /// 消息类型。
    #[serde(rename = "type")]
    message_type: &'static str,
    /// 连接内递增序号。
    sequence: u64,
    /// 保持 terminal 网格形状时发生变化的行。
    rows: Vec<crate::gui::terminal_host::TerminalRemoteRowPatch>,
    /// 当前 terminal 光标。
    cursor: crate::gui::terminal_host::TerminalRemoteCursor,
}

/// Agent 输出 WebSocket 客户端消息。
#[derive(Debug, Deserialize)]
struct RemoteAgentOutputClientMessage {
    /// 消息类型。
    #[serde(rename = "type")]
    message_type: String,
    /// 客户端回传的服务端序号。
    sequence: Option<u64>,
    /// resize 消息携带的 terminal 列数。
    cols: Option<u16>,
    /// resize 消息携带的 terminal 行数。
    rows: Option<u16>,
    /// scroll 消息携带的有符号滚动行数。
    lines: Option<i32>,
    /// scroll 消息携带的一基 terminal 列。
    col: Option<u16>,
    /// scroll 消息携带的一基 terminal 行。
    row: Option<u16>,
    /// key 消息携带的白名单按键名。
    key: Option<String>,
    /// Persisted session id used to reject stale history requests.
    session_id: Option<String>,
    /// Exclusive upper byte boundary for an older JSONL page.
    before_seek: Option<u64>,
}

/// HTTP JSON 图片输入请求。
#[derive(Debug, Clone, Deserialize)]
struct RemoteAgentImageHttpRequest {
    /// 对外稳定 workspace id。
    workspace_id: String,
    /// Agent row 数组下标。
    row_index: usize,
    /// Agent column 数组下标。
    col_index: usize,
    /// Agent 运行实例稳定 id。
    agent_id: String,
    /// 标准 base64 编码图片内容。
    image_base64: String,
    /// 图片 MIME 类型，目前只支持 image/png。
    mime_type: String,
}

/// workspace 列表响应。
#[derive(Debug, Clone, Serialize)]
struct WebWorkspaceResponse {
    /// Whether spotlight follows the first Agent whenever ordering changes.
    spotlight_rank_mode: bool,
    /// 所有已打开 workspace。
    workspaces: Vec<WebWorkspace>,
}

/// 单个 workspace 元数据。
#[derive(Debug, Clone, Serialize)]
struct WebWorkspace {
    /// 对外稳定 workspace id。
    workspace_id: String,
    /// UI 显示名称。
    name: String,
    /// workspace 绝对或用户打开时记录的路径。
    path: String,
    /// workspace 内 Agent 行。
    rows: Vec<RemoteAgentRow>,
}

/// 单个 Agent 行元数据。
#[derive(Debug, Clone, Serialize)]
struct RemoteAgentRow {
    /// Agent row 数组下标。
    row_index: usize,
    /// 当前行内所有列。
    cols: Vec<RemoteAgentColumn>,
}

/// 单个 Agent 列元数据。
#[derive(Debug, Clone, Serialize)]
struct RemoteAgentColumn {
    /// Agent column 数组下标。
    col_index: usize,
    /// 当前列内所有 agent tab。
    agents: Vec<RemoteAgent>,
}

/// 单个 Agent tab 元数据。
#[derive(Debug, Clone, Serialize)]
struct RemoteAgent {
    /// Agent 运行实例稳定 id。
    agent_id: String,
    /// UI 展示标题。
    title: String,
    /// Agent provider used to parse its persisted session JSONL.
    agent_kind: AgentKind,
    /// Last session id reported by Agent hooks.
    session_id: Option<String>,
    /// Whether this Agent belongs to the persisted spotlight browser.
    in_spotlight: bool,
    /// Persisted spotlight priority from 1 through 3.
    spotlight_level: Option<u8>,
    /// Last activity received from Agent hooks.
    activity: WorkspaceActivity,
    /// Whether the desktop user explicitly stopped the process.
    manually_stopped: bool,
    /// Runtime sequence assigned when this Agent most recently stopped.
    stopped_order: Option<u64>,
}

/// agent 操作成功响应。
#[derive(Debug, Clone, Serialize)]
struct RemoteAgentOkResponse {
    /// 操作是否成功。
    ok: bool,
}

/// remote API 错误响应外层。
#[derive(Debug, Clone, Serialize)]
struct RemoteErrorResponse {
    /// 稳定错误对象。
    error: RemoteErrorBody,
}

/// remote API 错误响应内容。
#[derive(Debug, Clone, Serialize)]
struct RemoteErrorBody {
    /// 稳定机器可读错误码。
    code: &'static str,
    /// 人类可读错误信息。
    message: String,
}

impl GsdvGuiApp {
    /// Restarts the embedded remote server listener from current runtime settings.
    pub(super) fn restart_remote_server(&mut self, ctx: &egui::Context, announce_stopped: bool) {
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
                    theme::warning(),
                );
            }
            return;
        }
        self.remote_server_task = Some(spawn_remote_server_listener(
            Arc::clone(&self.background_runtime),
            self.app_event_tx.clone(),
            self.repaint_controller.clone(),
            ctx.clone(),
            generation,
            settings,
        ));
    }

    /// Applies a remote server listener success event to visible UI state.
    pub(super) fn apply_remote_server_started(&mut self, generation: u64, address: String) {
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
            theme::success(),
        );
    }

    /// Applies a remote server listener failure event to visible UI state.
    pub(super) fn apply_remote_server_failed(&mut self, generation: u64, error: String) {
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
            theme::danger(),
        );
    }

    /// 处理 remote HTTP API 通过 AppEvent 投递的请求。
    pub(super) fn handle_remote_api_envelope(
        &mut self,
        ctx: &egui::Context,
        envelope: RemoteApiEnvelope,
    ) {
        let result = self.handle_remote_api_request(ctx, envelope.request);
        let _ = envelope.reply.send(result);
    }

    /// 在 GUI 主线程处理一个 remote API 请求。
    fn handle_remote_api_request(
        &mut self,
        ctx: &egui::Context,
        request: RemoteApiRequest,
    ) -> RemoteApiResult {
        match request {
            RemoteApiRequest::Workspace => {
                RemoteApiResult::Ok(RemoteApiPayload::Workspace(self.web_workspace_response()))
            }
            RemoteApiRequest::SpotlightRankMode(input) => {
                self.set_spotlight_rank_mode(input.enabled);
                RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
            }
            RemoteApiRequest::AgentInput(input) => self.handle_remote_agent_input(ctx, input),
            RemoteApiRequest::AgentEsc(target) => {
                self.handle_remote_agent_bytes(ctx, target, &[0x03], false)
            }
            RemoteApiRequest::AgentImage(input) => self.handle_remote_agent_image(ctx, input),
            RemoteApiRequest::AgentOutputSubscribe(target) => {
                self.handle_remote_agent_output_subscribe(ctx, target)
            }
            RemoteApiRequest::AgentSessionSubscribe(target) => {
                self.handle_remote_agent_session_subscribe(ctx, target)
            }
            RemoteApiRequest::AgentResize(input) => self.handle_remote_agent_resize(ctx, input),
            RemoteApiRequest::AgentScroll(input) => self.handle_remote_agent_scroll(input),
            RemoteApiRequest::AgentKey(input) => self.handle_remote_agent_key(input),
        }
    }

    /// 构造 Remote Web 的 workspace 元数据响应。
    fn web_workspace_response(&self) -> WebWorkspaceResponse {
        WebWorkspaceResponse {
            spotlight_rank_mode: self.spotlight_rank_mode,
            workspaces: self
                .workspaces
                .iter()
                .enumerate()
                .map(|(workspace_index, workspace)| {
                    web_workspace_from_view_data(
                        workspace,
                        self.terminal_hosts.get(workspace_index),
                        &self.spotlight_agents,
                        &self.spotlight_stopped_order,
                    )
                })
                .collect(),
        }
    }

    /// 处理 remote agent 文本输入。
    fn handle_remote_agent_input(
        &mut self,
        ctx: &egui::Context,
        input: RemoteAgentInput,
    ) -> RemoteApiResult {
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
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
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

    /// 处理 remote agent 图片输入。
    fn handle_remote_agent_image(
        &mut self,
        ctx: &egui::Context,
        input: RemoteAgentImage,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&input.target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
        ctx.copy_image(input.image);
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

    /// 处理 remote agent 原始控制字节输入。
    fn handle_remote_agent_bytes(
        &mut self,
        ctx: &egui::Context,
        target: RemoteAgentTarget,
        bytes: &[u8],
        submit: bool,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        host.write_bytes(bytes);
        if submit {
            host.submit_current_input();
        }
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }

    /// 处理 remote agent 输出订阅请求。
    fn handle_remote_agent_output_subscribe(
        &mut self,
        ctx: &egui::Context,
        target: RemoteAgentTarget,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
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
    fn handle_remote_agent_session_subscribe(
        &mut self,
        ctx: &egui::Context,
        target: RemoteAgentTarget,
    ) -> RemoteApiResult {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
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
    fn handle_remote_agent_scroll(&mut self, input: RemoteAgentScroll) -> RemoteApiResult {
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
    fn handle_remote_agent_key(&mut self, input: RemoteAgentKey) -> RemoteApiResult {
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
    fn handle_remote_agent_resize(
        &mut self,
        ctx: &egui::Context,
        input: RemoteAgentResize,
    ) -> RemoteApiResult {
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
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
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
    fn remote_agent_slot(&self, target: &RemoteAgentTarget) -> Option<(usize, AgentSlotId)> {
        if target.workspace_id.trim().is_empty() || target.agent_id.trim().is_empty() {
            return None;
        }
        self.workspaces
            .iter()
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
    fn remote_agent_host_mut(
        &mut self,
        workspace_index: usize,
        slot_id: &AgentSlotId,
    ) -> Option<&mut GuiTerminalHost> {
        self.terminal_hosts
            .get_mut(workspace_index)?
            .agents
            .get_mut(slot_id)?
            .host
            .as_mut()
    }

    /// 判断 remote 请求目标 agent 是否正在后台创建 terminal host。
    fn remote_agent_spawn_pending(&self, workspace_index: usize, slot_id: &AgentSlotId) -> bool {
        self.pending_terminal_spawns.contains(&TerminalSpawnKey {
            index: workspace_index,
            workspace_path: self
                .workspaces
                .get(workspace_index)
                .map(|workspace| workspace.path.clone())
                .unwrap_or_default(),
            kind: TerminalSurfaceKind::Agent,
            agent_slot: slot_id.clone(),
        })
    }

    /// 清理 remote WebSocket 退出后的 Agent terminal 占用状态。
    pub(super) fn apply_remote_agent_output_closed(
        &mut self,
        target: RemoteAgentTarget,
        session_id: u64,
    ) {
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return;
        };
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            return;
        };
        host.finish_remote_output_session(session_id);
    }
}

/// Spawns a listener task that owns the configured remote server port.
fn spawn_remote_server_listener(
    runtime: Arc<tokio::runtime::Runtime>,
    event_tx: AppEventSender,
    repaint_controller: repaint_gate::RepaintController,
    repaint_ctx: egui::Context,
    generation: u64,
    settings: RemoteServerSettings,
) -> tokio::task::JoinHandle<()> {
    runtime.spawn(async move {
        let address = settings.bind_address();
        match TcpListener::bind(&address).await {
            Ok(listener) => {
                run_remote_server_listener(
                    event_tx,
                    repaint_controller,
                    repaint_ctx,
                    generation,
                    address,
                    listener,
                )
                .await
            }
            Err(error) => {
                let _ = event_tx.send(AppEvent::RemoteServerFailed {
                    generation,
                    error: format!("{} ({error})", settings.bind_address()),
                });
            }
        }
    })
}

/// Runs the axum listener until the task is aborted or serving fails.
async fn run_remote_server_listener(
    event_tx: AppEventSender,
    repaint_controller: repaint_gate::RepaintController,
    repaint_ctx: egui::Context,
    generation: u64,
    configured_address: String,
    listener: TcpListener,
) {
    let address = listener
        .local_addr()
        .map(|address| address.to_string())
        .unwrap_or(configured_address);
    let _ = event_tx.send(AppEvent::RemoteServerStarted {
        generation,
        address,
    });
    let app = remote_router(RemoteApiState {
        event_tx: event_tx.clone(),
        repaint_ctx,
        repaint_controller,
        session_stream_hub: SessionStreamHub::default(),
    });
    if let Err(error) = axum::serve(listener, app).await {
        let _ = event_tx.send(AppEvent::RemoteServerFailed {
            generation,
            error: error.to_string(),
        });
    }
}

/// Builds the remote HTTP API router.
fn remote_router(state: RemoteApiState) -> Router {
    Router::new()
        .route("/api/workspace", get(web_workspace_handler))
        .route("/api/workspace/ws", get(web_workspace_ws_handler))
        .route(
            "/api/spotlight/rank-mode",
            post(remote_spotlight_rank_mode_handler),
        )
        .route("/api/agent/input", post(remote_agent_input_handler))
        .route("/api/agent/esc", post(remote_agent_esc_handler))
        .route("/api/agent/image", post(remote_agent_image_handler))
        .route("/api/agent/output/ws", get(remote_agent_output_ws_handler))
        .route(
            "/api/agent/session/ws",
            get(remote_agent_session_ws_handler),
        )
        .fallback(remote_web_handler)
        .with_state(state)
}

/// Handles embedded remote web frontend requests.
async fn remote_web_handler(uri: Uri) -> axum::response::Response {
    let path = uri.path();
    if path != "/" && !path.starts_with("/assets/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(asset) = remote_web_asset(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut response = axum::response::Response::new(Body::from(asset.bytes));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static(asset.mime),
    );
    response
}

/// Looks up an embedded remote web asset by request path.
fn remote_web_asset(path: &str) -> Option<&'static RemoteWebAsset> {
    REMOTE_WEB_ASSETS.iter().find(|asset| asset.path == path)
}

/// Handles workspace metadata requests.
async fn web_workspace_handler(State(state): State<RemoteApiState>) -> impl IntoResponse {
    dispatch_remote_api_request(state, RemoteApiRequest::Workspace).await
}

/// Handles the Web spotlight rank-mode checkbox.
///
/// Example: `{ "enabled": true }` -> persist and begin following the first Agent.
async fn remote_spotlight_rank_mode_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<RemoteSpotlightRankMode>, JsonRejection>,
) -> impl IntoResponse {
    let input = match json_payload(payload) {
        Ok(input) => input,
        Err(response) => return response,
    };
    dispatch_remote_api_request(state, RemoteApiRequest::SpotlightRankMode(input)).await
}

/// Upgrades a browser connection for live workspace/spotlight metadata snapshots.
///
/// Example: Agent `busy -> idle` -> the next changed snapshot reorders the sidebar.
async fn web_workspace_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
) -> axum::response::Response {
    ws.on_upgrade(|socket| run_web_workspace_socket(socket, state))
}

/// Streams changed workspace metadata and observes browser disconnects.
///
/// Example: unchanged snapshots are suppressed; a close frame ends the task.
async fn run_web_workspace_socket(mut socket: WebSocket, state: RemoteApiState) {
    let mut interval = tokio::time::interval(WEB_WORKSPACE_STREAM_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut last_payload = String::new();
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let result = dispatch_remote_api_request_once(
                    state.clone(),
                    RemoteApiRequest::Workspace,
                ).await;
                let RemoteApiResult::Ok(RemoteApiPayload::Workspace(response)) = result else {
                    break;
                };
                let Ok(payload) = serde_json::to_string(&response) else {
                    break;
                };
                if payload == last_payload {
                    continue;
                }
                last_payload.clone_from(&payload);
                if socket.send(Message::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
}

/// Handles agent text input requests.
async fn remote_agent_input_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<RemoteAgentInput>, JsonRejection>,
) -> impl IntoResponse {
    let input = match json_payload(payload) {
        Ok(input) => input,
        Err(response) => return response,
    };
    dispatch_remote_api_request(state, RemoteApiRequest::AgentInput(input)).await
}

/// Handles agent interrupt requests.
async fn remote_agent_esc_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<RemoteAgentTarget>, JsonRejection>,
) -> impl IntoResponse {
    let target = match json_payload(payload) {
        Ok(target) => target,
        Err(response) => return response,
    };
    dispatch_remote_api_request(state, RemoteApiRequest::AgentEsc(target)).await
}

/// Handles agent image input requests.
async fn remote_agent_image_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<RemoteAgentImageHttpRequest>, JsonRejection>,
) -> impl IntoResponse {
    let input = match json_payload(payload) {
        Ok(input) => input,
        Err(response) => return response,
    };
    let image = match decode_remote_agent_image(&input) {
        Ok(image) => image,
        Err(error) => return remote_error_response(error),
    };
    let target = RemoteAgentTarget {
        workspace_id: input.workspace_id,
        row_index: input.row_index,
        col_index: input.col_index,
        agent_id: input.agent_id,
    };
    dispatch_remote_api_request(
        state,
        RemoteApiRequest::AgentImage(RemoteAgentImage { target, image }),
    )
    .await
}

/// Handles agent terminal output WebSocket subscriptions.
async fn remote_agent_output_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<RemoteAgentOutputQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let target = RemoteAgentTarget {
        workspace_id: query.workspace_id,
        row_index: query.row_index,
        col_index: query.col_index,
        agent_id: query.agent_id,
    };
    let subscription =
        match dispatch_remote_agent_output_subscription(state.clone(), target.clone()).await {
            Ok(subscription) => subscription,
            Err(error) => return remote_error_response(error),
        };
    ws.on_upgrade(|socket| handle_remote_agent_output_socket(socket, subscription, state, target))
}

/// Handles lightweight persisted Agent session WebSocket subscriptions.
///
/// Example: `seek=4096` -> only JSONL bytes appended after byte 4096.
async fn remote_agent_session_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<RemoteAgentOutputQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let target = RemoteAgentTarget {
        workspace_id: query.workspace_id,
        row_index: query.row_index,
        col_index: query.col_index,
        agent_id: query.agent_id,
    };
    let descriptor =
        match dispatch_remote_agent_session_subscription(state.clone(), target.clone()).await {
            Ok(descriptor) => descriptor,
            Err(error) => return remote_error_response(error),
        };
    let client = state
        .session_stream_hub
        .subscribe(descriptor, query.session_id, query.seek);
    ws.on_upgrade(|socket| run_remote_agent_session_socket(socket, client, state, target))
}

/// Dispatches an API request through the unique AppEvent queue.
async fn dispatch_remote_api_request(
    state: RemoteApiState,
    request: RemoteApiRequest,
) -> axum::response::Response {
    let mut attempts = 0_usize;
    loop {
        let result = dispatch_remote_api_request_once(state.clone(), request.clone()).await;
        if !remote_api_result_is_agent_starting(&result)
            || attempts >= REMOTE_AGENT_START_RETRY_ATTEMPTS
        {
            return remote_api_result_response(result);
        }
        attempts += 1;
        tokio::time::sleep(REMOTE_AGENT_START_RETRY_INTERVAL).await;
    }
}

/// Dispatches one API request attempt through the unique AppEvent queue.
async fn dispatch_remote_api_request_once(
    state: RemoteApiState,
    request: RemoteApiRequest,
) -> RemoteApiResult {
    let (reply, response) = oneshot::channel();
    let envelope = RemoteApiEnvelope { request, reply };
    if state
        .event_tx
        .send(AppEvent::RemoteApiRequest(envelope))
        .is_err()
    {
        return RemoteApiResult::Err(remote_internal_error("app event queue is closed"));
    }
    state.repaint_controller.request_repaint(&state.repaint_ctx);
    match response.await {
        Ok(result) => result,
        Err(_) => RemoteApiResult::Err(remote_internal_error("remote api response was dropped")),
    }
}

/// Dispatches an agent output subscription request through AppEvent.
async fn dispatch_remote_agent_output_subscription(
    state: RemoteApiState,
    target: RemoteAgentTarget,
) -> Result<RemoteAgentOutputSubscription, RemoteApiError> {
    let mut attempts = 0_usize;
    loop {
        match dispatch_remote_api_request_once(
            state.clone(),
            RemoteApiRequest::AgentOutputSubscribe(target.clone()),
        )
        .await
        {
            RemoteApiResult::Ok(RemoteApiPayload::AgentOutputSubscription(subscription)) => {
                return Ok(*subscription);
            }
            RemoteApiResult::Ok(_) => {
                return Err(remote_internal_error(
                    "remote api returned unexpected output subscription payload",
                ));
            }
            RemoteApiResult::Err(error)
                if remote_error_is_agent_starting(&error)
                    && attempts < REMOTE_AGENT_START_RETRY_ATTEMPTS =>
            {
                attempts += 1;
                tokio::time::sleep(REMOTE_AGENT_START_RETRY_INTERVAL).await;
            }
            RemoteApiResult::Err(error) => return Err(error),
        }
    }
}

/// Dispatches one session-stream descriptor request through the GUI owner.
async fn dispatch_remote_agent_session_subscription(
    state: RemoteApiState,
    target: RemoteAgentTarget,
) -> Result<SessionStreamDescriptor, RemoteApiError> {
    let mut attempts = 0_usize;
    loop {
        match dispatch_remote_api_request_once(
            state.clone(),
            RemoteApiRequest::AgentSessionSubscribe(target.clone()),
        )
        .await
        {
            RemoteApiResult::Ok(RemoteApiPayload::AgentSessionSubscription(subscription)) => {
                return Ok(subscription);
            }
            RemoteApiResult::Ok(_) => {
                return Err(remote_internal_error(
                    "remote api returned unexpected session subscription payload",
                ));
            }
            RemoteApiResult::Err(error)
                if remote_error_is_agent_starting(&error)
                    && attempts < REMOTE_AGENT_START_RETRY_ATTEMPTS =>
            {
                attempts += 1;
                tokio::time::sleep(REMOTE_AGENT_START_RETRY_INTERVAL).await;
            }
            RemoteApiResult::Err(error) => return Err(error),
        }
    }
}

/// Dispatches a remote terminal resize request through AppEvent.
async fn dispatch_remote_agent_resize(
    state: &RemoteApiState,
    target: RemoteAgentTarget,
    cols: u16,
    rows: u16,
) {
    let (reply, response) = oneshot::channel();
    let envelope = RemoteApiEnvelope {
        request: RemoteApiRequest::AgentResize(RemoteAgentResize { target, cols, rows }),
        reply,
    };
    if state
        .event_tx
        .send(AppEvent::RemoteApiRequest(envelope))
        .is_err()
    {
        return;
    }
    state.repaint_controller.request_repaint(&state.repaint_ctx);
    let _ = response.await;
}

/// Queues one interactive terminal scroll without blocking the output socket.
/// Example: wheel frame -> AppEvent queued while WebSocket keeps sending patches.
fn dispatch_remote_agent_scroll(
    state: &RemoteApiState,
    target: RemoteAgentTarget,
    session_id: u64,
    lines: i32,
    pointer_cell: Option<(u16, u16)>,
) {
    let (reply, _response) = oneshot::channel();
    let envelope = RemoteApiEnvelope {
        request: RemoteApiRequest::AgentScroll(RemoteAgentScroll {
            target,
            session_id,
            lines,
            col: pointer_cell.map(|cell| cell.0),
            row: pointer_cell.map(|cell| cell.1),
        }),
        reply,
    };
    if state
        .event_tx
        .send(AppEvent::RemoteApiRequest(envelope))
        .is_ok()
    {
        // 滚轮是连续输入，业务结果不需要逐条回执。等待回执会阻塞同一
        // WebSocket 的输出 select，造成停手后才批量显示。
        state.repaint_controller.request_repaint(&state.repaint_ctx);
    }
}

/// Queues one validated Web key without blocking terminal output delivery.
///
/// Example: `Enter` -> AppEvent handles the active terminal keyboard protocol.
fn dispatch_remote_agent_key(
    state: &RemoteApiState,
    target: RemoteAgentTarget,
    session_id: Option<u64>,
    key: TerminalRemoteKey,
) {
    let (reply, _response) = oneshot::channel();
    let envelope = RemoteApiEnvelope {
        request: RemoteApiRequest::AgentKey(RemoteAgentKey {
            target,
            session_id,
            key,
        }),
        reply,
    };
    if state
        .event_tx
        .send(AppEvent::RemoteApiRequest(envelope))
        .is_ok()
    {
        state.repaint_controller.request_repaint(&state.repaint_ctx);
    }
}

/// Extracts a JSON payload or returns the stable remote error shape.
// The Err is the axum response the handler returns directly; boxing it would
// only add an allocation and an unbox at every call site.
#[allow(clippy::result_large_err)]
fn json_payload<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, axum::response::Response> {
    payload.map(|Json(value)| value).map_err(|error| {
        remote_error_response(remote_bad_request("invalid_json", error.body_text()))
    })
}

/// Extracts a query payload or returns the stable remote error shape.
// The Err is the axum response the handler returns directly; boxing it would
// only add an allocation and an unbox at every call site.
#[allow(clippy::result_large_err)]
fn query_payload<T>(
    payload: Result<Query<T>, QueryRejection>,
) -> Result<T, axum::response::Response> {
    payload.map(|Query(value)| value).map_err(|error| {
        remote_error_response(remote_bad_request("invalid_query", error.to_string()))
    })
}

/// Converts a remote API result into an HTTP response.
fn remote_api_result_response(result: RemoteApiResult) -> axum::response::Response {
    match result {
        RemoteApiResult::Ok(RemoteApiPayload::Workspace(payload)) => {
            (StatusCode::OK, Json(json!(payload))).into_response()
        }
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk) => (
            StatusCode::OK,
            Json(json!(RemoteAgentOkResponse { ok: true })),
        )
            .into_response(),
        RemoteApiResult::Ok(RemoteApiPayload::AgentOutputSubscription(_)) => remote_error_response(
            remote_internal_error("agent output subscription is websocket-only"),
        ),
        RemoteApiResult::Ok(RemoteApiPayload::AgentSessionSubscription(_)) => {
            remote_error_response(remote_internal_error(
                "agent session subscription is websocket-only",
            ))
        }
        RemoteApiResult::Err(error) => remote_error_response(error),
    }
}

/// Runs one upgraded agent output WebSocket connection.
async fn handle_remote_agent_output_socket(
    mut socket: WebSocket,
    subscription: RemoteAgentOutputSubscription,
    state: RemoteApiState,
    target: RemoteAgentTarget,
) {
    let session_id = subscription.session_id;
    run_remote_agent_output_socket(&mut socket, subscription, state.clone(), target.clone()).await;
    dispatch_remote_agent_output_closed(&state, target, session_id).await;
}

/// Runs one upgraded agent output WebSocket connection until it should close.
async fn run_remote_agent_output_socket(
    socket: &mut WebSocket,
    mut subscription: RemoteAgentOutputSubscription,
    state: RemoteApiState,
    target: RemoteAgentTarget,
) {
    let mut sequence = 1_u64;
    if !send_remote_agent_output_snapshot(socket, sequence, subscription.snapshot.clone()).await {
        return;
    }
    let mut output_frame_interval = tokio::time::interval(REMOTE_AGENT_OUTPUT_FRAME_INTERVAL);
    output_frame_interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut ping_interval = tokio::time::interval(REMOTE_AGENT_OUTPUT_PING_INTERVAL);
    ping_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut missed_pongs = 0_u8;
    let mut output_dirty = false;
    loop {
        tokio::select! {
            changed = subscription.source.changed() => {
                if !changed {
                    return;
                }
                output_dirty = true;
            }
            _ = output_frame_interval.tick() => {
                if output_dirty {
                    output_dirty = false;
                    if !send_remote_agent_output_update(socket, &mut subscription, &mut sequence).await {
                        return;
                    }
                }
            }
            _ = ping_interval.tick() => {
                missed_pongs = missed_pongs.saturating_add(1);
                if missed_pongs > REMOTE_AGENT_OUTPUT_MAX_MISSED_PONGS {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                }
                if !send_remote_agent_output_ping(socket).await {
                    return;
                }
            }
            disconnect = subscription.disconnect_rx.changed() => {
                if disconnect.is_err() || *subscription.disconnect_rx.borrow() {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                }
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else {
                    return;
                };
                if remote_agent_output_message_is_pong(&message) {
                    missed_pongs = 0;
                    continue;
                }
                if let Some((cols, rows)) = remote_agent_output_resize_message(&message) {
                    dispatch_remote_agent_resize(&state, target.clone(), cols, rows).await;
                    continue;
                }
                if let Some((lines, pointer_cell)) = remote_agent_output_scroll_message(&message) {
                    dispatch_remote_agent_scroll(
                        &state,
                        target.clone(),
                        subscription.session_id,
                        lines,
                        pointer_cell,
                    );
                    continue;
                }
                if let Some(key) = remote_agent_output_key_message(&message) {
                    dispatch_remote_agent_key(
                        &state,
                        target.clone(),
                        Some(subscription.session_id),
                        key,
                    );
                    continue;
                }
                if matches!(message, Message::Close(_)) {
                    return;
                }
            }
        }
    }
}

/// Runs one persisted-session WebSocket without reading terminal render state.
///
/// Example: Agent wakeup grows JSONL -> one binary range frame; key text -> PTY input.
async fn run_remote_agent_session_socket(
    mut socket: WebSocket,
    mut client: crate::gui::session_stream::SessionStreamClient,
    state: RemoteApiState,
    target: RemoteAgentTarget,
) {
    let mut ping_interval = tokio::time::interval(REMOTE_AGENT_OUTPUT_PING_INTERVAL);
    ping_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut missed_pongs = 0_u8;
    loop {
        tokio::select! {
            server_message = client.messages.recv() => {
                let Some(server_message) = server_message else {
                    return;
                };
                match server_message {
                    SessionStreamMessage::Reset {
                        session_id,
                        agent_kind,
                        seek,
                        available_seek,
                    } => {
                        let payload = json!({
                            "type": "session_reset",
                            "session_id": session_id,
                            "agent_kind": agent_kind.to_string(),
                            "seek": seek,
                            "available_seek": available_seek,
                        });
                        if socket.send(Message::Text(payload.to_string().into())).await.is_err() {
                            return;
                        }
                    }
                    SessionStreamMessage::Chunk {
                        from_seek,
                        to_seek,
                        bytes,
                    } => {
                        let mut frame = Vec::with_capacity(16 + bytes.len());
                        frame.extend_from_slice(&from_seek.to_le_bytes());
                        frame.extend_from_slice(&to_seek.to_le_bytes());
                        frame.extend_from_slice(&bytes);
                        if socket.send(Message::Binary(frame.into())).await.is_err() {
                            return;
                        }
                        client.acknowledge(to_seek);
                    }
                    SessionStreamMessage::History {
                        from_seek,
                        to_seek,
                        bytes,
                    } => {
                        let mut frame = Vec::with_capacity(16 + bytes.len());
                        frame.extend_from_slice(&from_seek.to_le_bytes());
                        frame.extend_from_slice(&to_seek.to_le_bytes());
                        frame.extend_from_slice(&bytes);
                        if socket.send(Message::Binary(frame.into())).await.is_err() {
                            return;
                        }
                    }
                }
            }
            _ = ping_interval.tick() => {
                missed_pongs = missed_pongs.saturating_add(1);
                if missed_pongs > REMOTE_AGENT_OUTPUT_MAX_MISSED_PONGS {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                }
                if !send_remote_agent_output_ping(&mut socket).await {
                    return;
                }
            }
            browser_message = socket.recv() => {
                let Some(Ok(browser_message)) = browser_message else {
                    return;
                };
                if remote_agent_output_message_is_pong(&browser_message) {
                    missed_pongs = 0;
                    continue;
                }
                if let Some((session_id, before_seek)) =
                    remote_agent_session_history_message(&browser_message)
                {
                    client.load_history(session_id, before_seek);
                    continue;
                }
                if let Some(key) = remote_agent_output_key_message(&browser_message) {
                    dispatch_remote_agent_key(
                        &state,
                        target.clone(),
                        None,
                        key,
                    );
                    continue;
                }
                if matches!(browser_message, Message::Close(_)) {
                    return;
                }
            }
        }
    }
}

/// Dispatches a remote output close event back through AppEvent.
async fn dispatch_remote_agent_output_closed(
    state: &RemoteApiState,
    target: RemoteAgentTarget,
    session_id: u64,
) {
    if state
        .event_tx
        .send(AppEvent::RemoteAgentOutputClosed { target, session_id })
        .is_err()
    {
        return;
    }
    state.repaint_controller.request_repaint(&state.repaint_ctx);
}

/// Sends a terminal output update when the subscribed grid changed.
async fn send_remote_agent_output_update(
    socket: &mut WebSocket,
    subscription: &mut RemoteAgentOutputSubscription,
    sequence: &mut u64,
) -> bool {
    match subscription.source.update_since(&mut subscription.state) {
        TerminalRemoteUpdate::Unchanged => true,
        TerminalRemoteUpdate::Append(append) => {
            *sequence = sequence.wrapping_add(1);
            send_remote_agent_output_append(socket, *sequence, append).await
        }
        TerminalRemoteUpdate::Patch(patch) => {
            *sequence = sequence.wrapping_add(1);
            send_remote_agent_output_patch(socket, *sequence, patch).await
        }
        TerminalRemoteUpdate::Snapshot(snapshot) => {
            *sequence = sequence.wrapping_add(1);
            send_remote_agent_output_snapshot(socket, *sequence, snapshot).await
        }
    }
}

/// Sends the initial terminal snapshot over WebSocket.
async fn send_remote_agent_output_snapshot(
    socket: &mut WebSocket,
    sequence: u64,
    snapshot: TerminalRemoteSnapshot,
) -> bool {
    let message = RemoteAgentOutputSnapshotMessage {
        message_type: "snapshot",
        sequence,
        cols: snapshot.cols,
        screen_rows: snapshot.screen_rows,
        rows: snapshot.rows,
        cursor: snapshot.cursor,
        palette: snapshot.palette,
        terminal_scroll: snapshot.terminal_scroll,
    };
    send_remote_agent_output_json(socket, &message).await
}

/// Sends append-only terminal rows over WebSocket.
async fn send_remote_agent_output_append(
    socket: &mut WebSocket,
    sequence: u64,
    append: crate::gui::terminal_host::TerminalRemoteAppend,
) -> bool {
    let message = RemoteAgentOutputAppendMessage {
        message_type: "append",
        sequence,
        rows: append.rows,
    };
    send_remote_agent_output_json(socket, &message).await
}

/// Sends changed full-screen TUI rows without replacing the browser grid.
/// Example: one spinner row changes -> one row patch.
async fn send_remote_agent_output_patch(
    socket: &mut WebSocket,
    sequence: u64,
    patch: crate::gui::terminal_host::TerminalRemotePatch,
) -> bool {
    let message = RemoteAgentOutputPatchMessage {
        message_type: "patch",
        sequence,
        rows: patch.rows,
        cursor: patch.cursor,
    };
    send_remote_agent_output_json(socket, &message).await
}

/// Sends a protocol heartbeat handled by the browser network stack.
/// Example: background-frozen page -> browser still replies with Pong.
async fn send_remote_agent_output_ping(socket: &mut WebSocket) -> bool {
    // 页面 JS 在移动端或后台标签中可能被冻结，不能依赖业务 JSON pong。
    // 协议级 Ping 由浏览器自动响应，也不会污染 terminal 消息 sequence。
    socket.send(Message::Ping(Vec::new().into())).await.is_ok()
}

/// Serializes and sends one remote output WebSocket message.
async fn send_remote_agent_output_json<T: Serialize>(socket: &mut WebSocket, message: &T) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    socket.send(Message::Text(text.into())).await.is_ok()
}

/// Detects JSON pong messages and WebSocket protocol pong frames.
fn remote_agent_output_message_is_pong(message: &Message) -> bool {
    match message {
        Message::Pong(_) => true,
        Message::Text(text) => serde_json::from_str::<RemoteAgentOutputClientMessage>(
            text.as_str(),
        )
        .is_ok_and(|message| {
            let _ = message.sequence;
            message.message_type == "pong"
        }),
        _ => false,
    }
}

/// Extracts one bounded persisted-session history request.
///
/// Example: session `a` before byte 4096 -> `Some(("a", 4096))`.
fn remote_agent_session_history_message(message: &Message) -> Option<(String, u64)> {
    let Message::Text(text) = message else {
        return None;
    };
    let message = serde_json::from_str::<RemoteAgentOutputClientMessage>(text.as_str()).ok()?;
    if message.message_type != "load_history" {
        return None;
    }
    let session_id = message.session_id?;
    let before_seek = message.before_seek?;
    if session_id.is_empty() || before_seek == 0 {
        return None;
    }
    Some((session_id, before_seek))
}

/// Extracts a browser terminal resize request from a WebSocket message.
fn remote_agent_output_resize_message(message: &Message) -> Option<(u16, u16)> {
    let Message::Text(text) = message else {
        return None;
    };
    let message = serde_json::from_str::<RemoteAgentOutputClientMessage>(text.as_str()).ok()?;
    if message.message_type != "resize" {
        return None;
    }
    let cols = message.cols?;
    let rows = message.rows?;
    if cols == 0 || rows == 0 {
        return None;
    }
    Some((cols, rows))
}

/// 解析有界滚轮请求，忽略零值、越界值及其他消息。
/// 例：{"type":"scroll","lines":3,"col":46,"row":13} -> Some((3, Some((46, 13))))。
fn remote_agent_output_scroll_message(message: &Message) -> Option<(i32, Option<(u16, u16)>)> {
    let Message::Text(text) = message else {
        return None;
    };
    let message = serde_json::from_str::<RemoteAgentOutputClientMessage>(text.as_str()).ok()?;
    let lines = message.lines?;
    if message.message_type != "scroll"
        || lines == 0
        || !(-REMOTE_AGENT_SCROLL_MAX_LINES..=REMOTE_AGENT_SCROLL_MAX_LINES).contains(&lines)
    {
        return None;
    }
    let pointer_cell = match (message.col, message.row) {
        (None, None) => None,
        (Some(col), Some(row))
            if col > 0
                && row > 0
                && col <= REMOTE_AGENT_RESIZE_MAX_COLS
                && row <= REMOTE_AGENT_RESIZE_MAX_ROWS =>
        {
            Some((col, row))
        }
        _ => return None,
    };
    Some((lines, pointer_cell))
}

/// Parses the six terminal keys accepted from the Web composer.
///
/// Example: `{"type":"key","key":"left"}` -> `Some(Left)`.
fn remote_agent_output_key_message(message: &Message) -> Option<TerminalRemoteKey> {
    let Message::Text(text) = message else {
        return None;
    };
    let message = serde_json::from_str::<RemoteAgentOutputClientMessage>(text.as_str()).ok()?;
    if message.message_type != "key" {
        return None;
    }
    match message.key?.as_str() {
        "up" => Some(TerminalRemoteKey::Up),
        "down" => Some(TerminalRemoteKey::Down),
        "left" => Some(TerminalRemoteKey::Left),
        "right" => Some(TerminalRemoteKey::Right),
        "enter" => Some(TerminalRemoteKey::Enter),
        "esc" => Some(TerminalRemoteKey::Escape),
        _ => None,
    }
}

/// Converts a remote API error into an HTTP response.
fn remote_error_response(error: RemoteApiError) -> axum::response::Response {
    (
        error.status,
        Json(json!(RemoteErrorResponse {
            error: RemoteErrorBody {
                code: error.code,
                message: error.message,
            },
        })),
    )
        .into_response()
}

/// Checks whether an API result means the target agent host is still starting.
fn remote_api_result_is_agent_starting(result: &RemoteApiResult) -> bool {
    matches!(result, RemoteApiResult::Err(error) if remote_error_is_agent_starting(error))
}

/// Checks whether an API error is the internal remote agent startup sentinel.
fn remote_error_is_agent_starting(error: &RemoteApiError) -> bool {
    error.code == "agent_starting"
}

/// Builds a 400 remote API error.
fn remote_bad_request(code: &'static str, message: impl Into<String>) -> RemoteApiError {
    RemoteApiError {
        status: StatusCode::BAD_REQUEST,
        code,
        message: message.into(),
    }
}

/// Builds an internal retry sentinel for agents that are valid but still spawning.
fn remote_agent_starting() -> RemoteApiError {
    RemoteApiError {
        status: StatusCode::SERVICE_UNAVAILABLE,
        code: "agent_starting",
        message: "agent terminal is still starting".to_string(),
    }
}

/// Builds a 409 remote API error for an already-connected agent output stream.
fn remote_agent_already_connected() -> RemoteApiError {
    RemoteApiError {
        status: StatusCode::CONFLICT,
        code: "agent_output_already_connected",
        message: "agent output is already connected from remote web".to_string(),
    }
}

/// Builds the shared 404 remote API error.
fn remote_not_found() -> RemoteApiError {
    RemoteApiError {
        status: StatusCode::NOT_FOUND,
        code: "agent_not_found",
        message: "agent not found".to_string(),
    }
}

/// Builds a 500 remote API error.
fn remote_internal_error(message: impl Into<String>) -> RemoteApiError {
    RemoteApiError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        code: "internal_error",
        message: message.into(),
    }
}

/// Decodes remote image JSON into egui image data.
fn decode_remote_agent_image(
    input: &RemoteAgentImageHttpRequest,
) -> Result<egui::ColorImage, RemoteApiError> {
    if input.mime_type.trim() != "image/png" {
        return Err(remote_bad_request(
            "unsupported_image_type",
            "only image/png is supported",
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(input.image_base64.trim())
        .map_err(|error| remote_bad_request("invalid_image_base64", error.to_string()))?;
    let image = image::load_from_memory(&bytes)
        .map_err(|error| remote_bad_request("invalid_image", error.to_string()))?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    ))
}

/// Converts workspace view data into remote API metadata.
fn web_workspace_from_view_data(
    workspace: &WorkspaceViewData,
    hosts: Option<&WorkspaceTerminalHosts>,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_stopped_order: &BTreeMap<String, u64>,
) -> WebWorkspace {
    WebWorkspace {
        workspace_id: data::workspace_store_key(&workspace.path),
        name: workspace.name.clone(),
        path: workspace.path.display().to_string(),
        rows: workspace
            .agent_rows
            .iter()
            .enumerate()
            .map(|(row_index, row)| {
                remote_agent_row_from_view_data(
                    workspace,
                    hosts,
                    spotlight_agents,
                    spotlight_stopped_order,
                    row_index,
                    row,
                )
            })
            .collect(),
    }
}

/// Converts an Agent row into remote API metadata.
fn remote_agent_row_from_view_data(
    workspace: &WorkspaceViewData,
    hosts: Option<&WorkspaceTerminalHosts>,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_stopped_order: &BTreeMap<String, u64>,
    row_index: usize,
    row: &data::AgentRowViewData,
) -> RemoteAgentRow {
    RemoteAgentRow {
        row_index,
        cols: row
            .columns
            .iter()
            .enumerate()
            .map(|(col_index, column)| {
                remote_agent_column_from_view_data(
                    workspace,
                    hosts,
                    spotlight_agents,
                    spotlight_stopped_order,
                    col_index,
                    column,
                )
            })
            .collect(),
    }
}

/// Converts an Agent column into remote API metadata.
fn remote_agent_column_from_view_data(
    workspace: &WorkspaceViewData,
    hosts: Option<&WorkspaceTerminalHosts>,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_stopped_order: &BTreeMap<String, u64>,
    col_index: usize,
    column: &data::AgentColumnViewData,
) -> RemoteAgentColumn {
    RemoteAgentColumn {
        col_index,
        agents: column
            .tabs
            .iter()
            .filter_map(|slot| {
                remote_agent_from_column_slot(
                    workspace,
                    hosts,
                    spotlight_agents,
                    spotlight_stopped_order,
                    slot,
                )
            })
            .collect(),
    }
}

/// Converts one column slot into remote Agent metadata.
fn remote_agent_from_column_slot(
    workspace: &WorkspaceViewData,
    hosts: Option<&WorkspaceTerminalHosts>,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_stopped_order: &BTreeMap<String, u64>,
    slot: &data::AgentColumnSlot,
) -> Option<RemoteAgent> {
    match slot {
        data::AgentColumnSlot::Main => Some(RemoteAgent {
            agent_id: workspace.agent_id.clone(),
            title: "main".to_string(),
            agent_kind: workspace.agent_kind,
            session_id: workspace.session_id.clone(),
            in_spotlight: spotlight_agents.contains_key(&workspace.agent_id),
            spotlight_level: spotlight_agents.get(&workspace.agent_id).copied(),
            activity: workspace.activity,
            manually_stopped: hosts
                .and_then(|hosts| hosts.agents.get(&AgentSlotId::Main))
                .is_some_and(|slot| slot.manually_stopped),
            stopped_order: spotlight_stopped_order.get(&workspace.agent_id).copied(),
        }),
        data::AgentColumnSlot::Subagent(id) => workspace
            .subagents
            .iter()
            .find(|subagent| subagent.id == *id)
            .map(|subagent| RemoteAgent {
                agent_id: subagent.agent_id.clone(),
                title: subagent.name.clone(),
                agent_kind: subagent.agent_kind,
                session_id: subagent.session_id.clone(),
                in_spotlight: spotlight_agents.contains_key(&subagent.agent_id),
                spotlight_level: spotlight_agents.get(&subagent.agent_id).copied(),
                activity: subagent.activity,
                manually_stopped: hosts
                    .and_then(|hosts| {
                        hosts
                            .agents
                            .get(&AgentSlotId::Subagent(subagent.id.clone()))
                    })
                    .is_some_and(|slot| slot.manually_stopped),
                stopped_order: spotlight_stopped_order.get(&subagent.agent_id).copied(),
            }),
    }
}

/// Resolves a remote column target into an Agent slot id.
fn remote_column_agent_slot(
    workspace: &WorkspaceViewData,
    column: &data::AgentColumnViewData,
    agent_id: &str,
) -> Option<AgentSlotId> {
    column.tabs.iter().find_map(|slot| match slot {
        data::AgentColumnSlot::Main if workspace.agent_id == agent_id => Some(AgentSlotId::Main),
        data::AgentColumnSlot::Main => None,
        data::AgentColumnSlot::Subagent(id) => workspace
            .subagents
            .iter()
            .find(|subagent| subagent.id == *id && subagent.agent_id == agent_id)
            .map(|subagent| AgentSlotId::Subagent(subagent.id.clone())),
    })
}
