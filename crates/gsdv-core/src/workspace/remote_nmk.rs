//! The NMK page of the remote Web UI: the user's questions, the document tree, and each NMK
//! agent's conversation, input and Live Panels, addressed by NMK agent id (`n-i-…`, `m1`, `k13`).
//!
//! Handlers here only parse requests and forward them through the remote request -> drain path
//! (`controller/remote_nmk.rs` answers from memory or dispatches work); the page data types and
//! their pure builders live here too.
use super::remote::{
    RemoteApiError, RemoteApiPayload, RemoteApiRequest, RemoteApiResult, RemoteApiState,
    RemoteImageStage, decode_remote_image, deliver_remote_image, dispatch_remote_api_request,
    dispatch_remote_api_request_once, json_payload, query_payload, remote_error_response,
    remote_internal_error, run_remote_agent_session_socket, stream_changed_snapshots,
};
use super::terminal_host::TerminalRemoteKey;
use crate::nmk_model::{NmkDecision, NmkState};
use crate::panel::model::{BlockBuffer, PanelBlock, WorkspacePanels};
use crate::panel::protocol::{BlockKind, StepState};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use pulldown_cmark::{CodeBlockKind, Event, Tag};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::MissedTickBehavior;

/// Error code of an NMK agent without a process: viewing does not start it, input does.
pub const NMK_AGENT_NOT_RUNNING: &str = "agent_not_running";

/// How often a session socket of a stopped NMK agent checks whether it started.
const NMK_AGENT_START_POLL: Duration = Duration::from_secs(1);

/// How often a panel socket asks the drain whether the panels changed.
const NMK_PANEL_POLL: Duration = Duration::from_millis(250);

/// One NMK agent of one workspace.
#[derive(Debug, Clone, Deserialize)]
pub struct NmkAgentTarget {
    /// 对外稳定 workspace id, e.g. the store key of `/w`.
    pub workspace_id: String,
    /// NMK agent id, e.g. "n-i-export", "m1" or "k13".
    pub agent: String,
}

/// Text the user sends to an NMK agent.
#[derive(Debug, Clone, Deserialize)]
pub struct NmkAgentInput {
    /// 对外稳定 workspace id.
    pub workspace_id: String,
    /// NMK agent id, e.g. "k13".
    pub agent: String,
    /// The message, submitted as one line of input, e.g. "继续".
    pub text: String,
}

/// The user's words about a tree node (the tree's 「改」), sent to the node's owner N.
#[derive(Debug, Clone, Deserialize)]
pub struct NmkTell {
    /// 对外稳定 workspace id.
    pub workspace_id: String,
    /// The node, e.g. "n-root-r001-p001-t001".
    pub node_id: String,
    /// What the user says about it, e.g. "先做后端".
    pub text: String,
}

/// Query of the snapshot routes, e.g. `?workspace_id=abc`.
#[derive(Debug, Clone, Deserialize)]
struct NmkWorkspaceQuery {
    /// 对外稳定 workspace id.
    workspace_id: String,
}

/// Query of an agent's session WebSocket, e.g. `?workspace_id=abc&agent=k1&seek=4096`.
#[derive(Debug, Clone, Deserialize)]
struct NmkSessionQuery {
    /// 对外稳定 workspace id.
    workspace_id: String,
    /// NMK agent id.
    agent: String,
    /// Browser's current persisted session id for reconnect resume.
    #[serde(default)]
    session_id: String,
    /// Browser's last acknowledged byte offset in that session file.
    #[serde(default)]
    seek: u64,
}

/// HTTP JSON image for an NMK agent.
#[derive(Debug, Clone, Deserialize)]
struct NmkAgentImageHttpRequest {
    /// 对外稳定 workspace id.
    workspace_id: String,
    /// NMK agent id.
    agent: String,
    /// 标准 base64 编码图片内容。
    image_base64: String,
    /// 图片 MIME 类型，目前只支持 image/png。
    mime_type: String,
}

/// A request of the NMK page, answered by the drain.
#[derive(Clone)]
pub enum NmkApiRequest {
    /// The page snapshot of a workspace, by workspace id.
    Snapshot(String),
    /// Text for an agent; an agent without a process is started first.
    Input(NmkAgentInput),
    /// One whitelisted key from the agent's session socket.
    Key(NmkAgentTarget, TerminalRemoteKey),
    /// One stage of an image for the agent.
    Image(NmkAgentTarget, RemoteImageStage),
    /// The session-file stream descriptor of a running agent.
    SessionSubscribe(NmkAgentTarget),
    /// The user's words about a tree node (「改」), for the node's owner N.
    Tell(NmkTell),
    /// The agent's open panels, unless nothing changed since the given panel revision.
    Panels(NmkAgentTarget, Option<u64>),
}

/// NMK page data the drain returns.
pub enum NmkApiPayload {
    /// The page snapshot.
    Snapshot(NmkSnapshot),
    /// The agent's panels with the panel revision they were read at; None when unchanged.
    Panels(Option<(u64, NmkPanels)>),
}

/// What the NMK page shows for one workspace.
#[derive(Debug, Clone, Serialize)]
pub struct NmkSnapshot {
    /// 对外稳定 workspace id.
    pub workspace_id: String,
    /// Workspace display name, e.g. "shop".
    pub name: String,
    /// The user's pending questions, in ledger order.
    pub questions: Vec<NmkQuestion>,
    /// Rows of the document tree, in display order.
    pub tree: Vec<NmkTreeRow>,
}

/// One question waiting for the user.
#[derive(Debug, Clone, Serialize)]
pub struct NmkQuestion {
    /// Decision id, e.g. "d7".
    pub id: String,
    /// The agent that asked and takes the answer, e.g. "n-i-export".
    pub agent: String,
    /// That agent's caption as the tree names it, e.g. "N · export".
    pub agent_label: String,
    /// The question, e.g. "导出要不要 Excel？".
    pub question: String,
    /// The choices as written, e.g. ["只要 CSV", "CSV 和 Excel"].
    pub options: Vec<String>,
    /// The recommended choice, e.g. Some("只要 CSV").
    pub recommend: Option<String>,
    /// Whole minutes it has waited; None for a record without its time.
    pub waited_minutes: Option<u64>,
}

/// One row of the document tree, from the shared tree model ([`crate::nmk_tree`]).
#[derive(Debug, Clone, Serialize)]
pub struct NmkTreeRow {
    /// Indent depth, e.g. 0 for a repository, 3 for a step or a `↗` row under a task.
    pub level: usize,
    /// The node's id (for a `↗` row the referenced node), e.g. "n-root-r001-p001-t001".
    pub node_id: String,
    /// Reference-style ID, e.g. "orbitws#t001"; a repository's is its name.
    pub id: String,
    /// For a `↗` row, the node it jumps to; None for an ordinary row.
    #[serde(rename = "ref")]
    pub target: Option<String>,
    /// Full title, e.g. "Delete API".
    pub title: String,
    /// The status the row shows folded or not (its own in-flight one, else the first in flight
    /// under it, else its own); None when it has none.
    pub status: Option<NmkTreeStatus>,
    /// Nodes under it with an in-flight change, e.g. 3.
    pub in_flight: usize,
    /// The N that owns the node, e.g. "n-i-fav-delete".
    pub owner: String,
    /// The Ks on its in-flight change, e.g. ["k13"].
    pub workers: Vec<String>,
    /// Questions for the user from the node and the nodes under it, e.g. 1.
    pub questions: usize,
}

/// A tree row's status as the page shows it right-aligned.
#[derive(Debug, Clone, Serialize)]
pub struct NmkTreeStatus {
    /// How it reads: moving, waiting or landed.
    pub kind: crate::nmk_tree::StatusKind,
    /// The words without the time, e.g. "等 d165", "K13 开发中".
    pub text: String,
    /// What it waits for, e.g. Some("d165").
    pub waits_for: Option<String>,
    /// Whole minutes it has waited, for a waiting status, e.g. Some(12).
    pub minutes: Option<u64>,
}

/// One agent's open Live Panels.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NmkPanels {
    /// Panels in the workspace's panel order.
    pub panels: Vec<NmkPanel>,
}

/// One Live Panel as the page renders it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NmkPanel {
    /// Panel id, e.g. "report".
    pub id: String,
    /// Panel title, e.g. "Test run".
    pub title: String,
    /// Blocks in order, containers flattened.
    pub blocks: Vec<NmkPanelBlock>,
}

/// One panel block in a form the page renders as is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NmkPanelBlock {
    /// Markdown text, figure fences cut out, e.g. "## Result\n\nAll green.".
    Md {
        /// The Markdown source.
        text: String,
    },
    /// A table with its rows.
    Table {
        /// Column names, e.g. ["case", "result"].
        columns: Vec<String>,
        /// Cell text per row, e.g. [["login", "ok"]].
        rows: Vec<Vec<String>>,
    },
    /// Plain text: logs, stats, progress, steps.
    Text {
        /// The text, line breaks kept, e.g. "✓ build\n◐ test".
        text: String,
    },
    /// A figure the page does not draw yet (chart, g6, mermaid, image): a placeholder line.
    Figure {
        /// What it is, e.g. "chart".
        kind: String,
    },
}

/// Routes of the NMK page, merged into the remote router.
///
/// Example: `GET /api/nmk?workspace_id=abc` -> the page snapshot.
pub(super) fn nmk_routes() -> Router<RemoteApiState> {
    Router::new()
        .route("/api/nmk", get(nmk_snapshot_handler))
        .route("/api/nmk/ws", get(nmk_snapshot_ws_handler))
        .route("/api/nmk/tell", post(nmk_tell_handler))
        .route("/api/nmk/agent/input", post(nmk_agent_input_handler))
        .route("/api/nmk/agent/image", post(nmk_agent_image_handler))
        .route(
            "/api/nmk/agent/session/ws",
            get(nmk_agent_session_ws_handler),
        )
        .route("/api/nmk/agent/panel/ws", get(nmk_agent_panel_ws_handler))
}

/// Converts NMK page data into an HTTP response; panels are WebSocket-only.
///
/// Example: Snapshot(..) -> 200 with its JSON.
pub(super) fn nmk_payload_response(payload: NmkApiPayload) -> axum::response::Response {
    match payload {
        NmkApiPayload::Snapshot(snapshot) => (StatusCode::OK, Json(snapshot)).into_response(),
        NmkApiPayload::Panels(_) => {
            remote_error_response(remote_internal_error("nmk panels are websocket-only"))
        }
    }
}

/// 404 for a workspace without the NMK view or an id that is not one of its agents.
///
/// Example: `agent=k99` in a workspace without k99 -> 404 `nmk_not_found`.
pub fn remote_nmk_not_found() -> RemoteApiError {
    RemoteApiError {
        status: StatusCode::NOT_FOUND,
        code: "nmk_not_found",
        message: "NMK workspace or agent not found".to_string(),
    }
}

/// Handles `GET /api/nmk`.
///
/// Example: `?workspace_id=abc` -> `{"questions":[…],"tree":[…],…}`.
async fn nmk_snapshot_handler(
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkWorkspaceQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    dispatch_remote_api_request(
        state,
        RemoteApiRequest::Nmk(NmkApiRequest::Snapshot(query.workspace_id)),
    )
    .await
}

/// Handles `GET /api/nmk/ws`: the snapshot, then again each time it changed.
///
/// Example: a new question -> one more snapshot frame; no change -> nothing sent.
async fn nmk_snapshot_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkWorkspaceQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let request = RemoteApiRequest::Nmk(NmkApiRequest::Snapshot(query.workspace_id));
    ws.on_upgrade(|socket| {
        stream_changed_snapshots(socket, state, request, |result| {
            let RemoteApiResult::Ok(RemoteApiPayload::Nmk(NmkApiPayload::Snapshot(snapshot))) =
                result
            else {
                return None;
            };
            serde_json::to_string(&snapshot).ok()
        })
    })
}

/// Handles `POST /api/nmk/agent/input`.
///
/// Example: `{"workspace_id":"abc","agent":"k1","text":"继续"}` -> `{"ok":true}`.
async fn nmk_agent_input_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<NmkAgentInput>, JsonRejection>,
) -> axum::response::Response {
    let input = match json_payload(payload) {
        Ok(input) => input,
        Err(response) => return response,
    };
    dispatch_remote_api_request(state, RemoteApiRequest::Nmk(NmkApiRequest::Input(input))).await
}

/// Handles `POST /api/nmk/tell`: the tree's 「改」, one note for the node's owner N.
///
/// Example: `{"workspace_id":"abc","node_id":"n-…-t001","text":"先做后端"}` -> `{"ok":true}`;
/// the owner N reads 「用户对 <ref 标题> 说：先做后端」.
async fn nmk_tell_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<NmkTell>, JsonRejection>,
) -> axum::response::Response {
    let tell = match json_payload(payload) {
        Ok(tell) => tell,
        Err(response) => return response,
    };
    dispatch_remote_api_request(state, RemoteApiRequest::Nmk(NmkApiRequest::Tell(tell))).await
}

/// Handles `POST /api/nmk/agent/image` the way the Agent page's image route does.
///
/// Example: a PNG for k1 -> clipboard image, paste key and submit in k1's terminal.
async fn nmk_agent_image_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<NmkAgentImageHttpRequest>, JsonRejection>,
) -> axum::response::Response {
    let input = match json_payload(payload) {
        Ok(input) => input,
        Err(response) => return response,
    };
    let image = match decode_remote_image(&input.mime_type, &input.image_base64) {
        Ok(image) => image,
        Err(error) => return remote_error_response(error),
    };
    let target = NmkAgentTarget {
        workspace_id: input.workspace_id,
        agent: input.agent,
    };
    deliver_remote_image(state, image, move |stage| {
        RemoteApiRequest::Nmk(NmkApiRequest::Image(target.clone(), stage))
    })
    .await
}

/// Handles `GET /api/nmk/agent/session/ws`: the agent's conversation as the Agent page streams
/// it; a stopped agent gets one `{"type":"agent_not_running"}` and the stream begins once it
/// runs.
///
/// Example: k1 running -> session_reset, then JSONL ranges.
async fn nmk_agent_session_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkSessionQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    ws.on_upgrade(|socket| run_nmk_session_socket(socket, state, query))
}

/// Waits until the agent runs (telling the browser once that it does not), then serves its
/// session stream; any other error is sent as `{"type":"error",…}` and closes the socket.
///
/// Example: k1 stopped, the user sends text -> k1 starts -> session_reset follows.
async fn run_nmk_session_socket(
    mut socket: WebSocket,
    state: RemoteApiState,
    query: NmkSessionQuery,
) {
    let target = NmkAgentTarget {
        workspace_id: query.workspace_id,
        agent: query.agent,
    };
    let mut told = false;
    loop {
        let request = RemoteApiRequest::Nmk(NmkApiRequest::SessionSubscribe(target.clone()));
        match dispatch_remote_api_request_once(state.clone(), request).await {
            RemoteApiResult::Ok(RemoteApiPayload::AgentSessionSubscription(descriptor)) => {
                let client =
                    state
                        .session_stream_hub
                        .subscribe(descriptor, query.session_id, query.seek);
                run_remote_agent_session_socket(socket, client, state, move |key| {
                    RemoteApiRequest::Nmk(NmkApiRequest::Key(target.clone(), key))
                })
                .await;
                return;
            }
            RemoteApiResult::Err(error)
                if error.code == NMK_AGENT_NOT_RUNNING || error.code == "agent_starting" =>
            {
                if error.code == NMK_AGENT_NOT_RUNNING && !told {
                    told = true;
                    let notice = serde_json::json!({"type": NMK_AGENT_NOT_RUNNING});
                    if socket
                        .send(Message::Text(notice.to_string().into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(NMK_AGENT_START_POLL) => {}
                    message = socket.recv() => {
                        if matches!(message, None | Some(Err(_)) | Some(Ok(Message::Close(_)))) {
                            return;
                        }
                    }
                }
            }
            RemoteApiResult::Err(error) => {
                let notice = serde_json::json!({
                    "type": "error", "code": error.code, "message": error.message,
                });
                let _ = socket.send(Message::Text(notice.to_string().into())).await;
                let _ = socket.send(Message::Close(None)).await;
                return;
            }
            RemoteApiResult::Ok(_) => return,
        }
    }
}

/// Handles `GET /api/nmk/agent/panel/ws`: the agent's open panels, then again each time they
/// changed.
///
/// Example: k1 updates its panel -> one `{"panels":[…]}` frame.
async fn nmk_agent_panel_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkAgentTarget>, QueryRejection>,
) -> axum::response::Response {
    let target = match query_payload(query) {
        Ok(target) => target,
        Err(response) => return response,
    };
    ws.on_upgrade(|socket| run_nmk_panel_socket(socket, state, target))
}

/// Polls the agent's panels by panel revision and sends them when their content changed.
///
/// Example: revision unchanged -> the drain answers None and nothing is built or sent.
async fn run_nmk_panel_socket(
    mut socket: WebSocket,
    state: RemoteApiState,
    target: NmkAgentTarget,
) {
    let mut interval = tokio::time::interval(NMK_PANEL_POLL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut since = None;
    let mut last = String::new();
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let request = RemoteApiRequest::Nmk(NmkApiRequest::Panels(target.clone(), since));
                let result = dispatch_remote_api_request_once(state.clone(), request).await;
                let RemoteApiResult::Ok(RemoteApiPayload::Nmk(NmkApiPayload::Panels(panels))) =
                    result
                else {
                    break;
                };
                let Some((rev, panels)) = panels else {
                    continue;
                };
                since = Some(rev);
                let Ok(payload) = serde_json::to_string(&panels) else {
                    break;
                };
                if payload == last {
                    continue;
                }
                last.clone_from(&payload);
                if socket.send(Message::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            message = socket.recv() => {
                if matches!(message, None | Some(Err(_)) | Some(Ok(Message::Close(_)))) {
                    break;
                }
            }
        }
    }
}

/// The user's questions as the page lists them, with each asker's caption from `label`.
///
/// Example: d7 asked by n-i-export 3 minutes before `now` -> [{id: "d7", agent: "n-i-export",
/// agent_label: "N · export", waited_minutes: Some(3), …}].
pub fn nmk_questions(
    state: &NmkState,
    now: u64,
    label: impl Fn(&str) -> String,
) -> Vec<NmkQuestion> {
    crate::nmk_replies::questions(state)
        .map(
            |(agent, id, decision): (&str, &str, &NmkDecision)| NmkQuestion {
                id: id.to_owned(),
                agent: agent.to_owned(),
                agent_label: label(agent),
                question: decision.question.clone(),
                options: decision.options.clone(),
                recommend: decision.recommend.clone(),
                waited_minutes: (decision.at > 0).then(|| now.saturating_sub(decision.at) / 60_000),
            },
        )
        .collect()
}

/// The shared tree model's rows in page form, with waits measured at `now` (unix ms).
///
/// Example: a `↗ svc-b#bbbbbb` row -> {node_id: bbbbbb's node, ref: Some(that node), …}; a step
/// waiting for d165 since 12 min -> status {kind: waiting, text: "等 d165", minutes: Some(12)}.
pub fn nmk_tree_rows(rows: &[crate::nmk_tree::Row], now: u64) -> Vec<NmkTreeRow> {
    rows.iter()
        .map(|row| NmkTreeRow {
            level: row.depth,
            node_id: row.node.clone(),
            id: row.id.clone(),
            target: row
                .target
                .filter(|_| row.reference)
                .and_then(|at| rows.get(at))
                .map(|target| target.node.clone()),
            title: row.title.clone(),
            status: row.folded_status().map(|status| NmkTreeStatus {
                kind: status.kind,
                text: status.text.clone(),
                waits_for: status.waits_for.clone(),
                minutes: status.minutes(now),
            }),
            in_flight: row.in_flight,
            owner: row.owner.clone(),
            workers: row.workers.clone(),
            questions: row.questions + row.questions_below,
        })
        .collect()
}

/// The open panels the terminal of `agent` wrote, in panel order.
///
/// Example: (panels with "report" written by agent:k1, "k1") -> one NmkPanel "report"; ("k2")
/// -> none.
pub fn nmk_panels(panels: Option<&WorkspacePanels>, agent: &str) -> NmkPanels {
    let terminal = format!("agent:{agent}");
    let panels = panels
        .map(WorkspacePanels::panels)
        .unwrap_or_default()
        .iter()
        .filter(|panel| panel.terminal.as_deref() == Some(terminal.as_str()))
        .map(|panel| {
            let mut blocks = Vec::new();
            for block in &panel.blocks {
                push_panel_block(block, &mut blocks);
            }
            NmkPanel {
                id: panel.id.clone(),
                title: panel.title.clone(),
                blocks,
            }
        })
        .collect();
    NmkPanels { panels }
}

/// Append one model block in page form; a row or column appends its children in order.
///
/// Example: md "A\n```chart\n{}\n```\nB" -> [Md "A", Figure chart, Md "B"].
fn push_panel_block(block: &PanelBlock, out: &mut Vec<NmkPanelBlock>) {
    let text = |text: String| NmkPanelBlock::Text { text };
    match &block.kind {
        BlockKind::Md(md) => {
            let source = block.file_text.as_deref().unwrap_or(&md.text);
            push_markdown(source, out);
        }
        BlockKind::Chart(_) => out.push(NmkPanelBlock::Figure {
            kind: "chart".to_owned(),
        }),
        BlockKind::Image(_) => out.push(NmkPanelBlock::Figure {
            kind: "image".to_owned(),
        }),
        BlockKind::Table(table) => {
            let rows = match &block.buffer {
                BlockBuffer::Table(rows) => rows.iter().cloned().collect(),
                _ => Vec::new(),
            };
            out.push(NmkPanelBlock::Table {
                columns: table.columns.clone(),
                rows,
            });
        }
        BlockKind::Log(_) => {
            if let BlockBuffer::Log(lines) = &block.buffer {
                out.push(text(lines.iter().cloned().collect::<Vec<_>>().join("\n")));
            }
        }
        BlockKind::Stat(stat) => {
            let mut line = stat
                .label
                .clone()
                .map_or_else(String::new, |label| label + ": ");
            line.push_str(&stat.value);
            if let Some(delta) = &stat.delta {
                line.push_str(&format!(" ({delta})"));
            }
            out.push(text(line));
        }
        BlockKind::Progress(progress) => {
            let share = progress
                .fraction()
                .map_or_else(|| "…".to_owned(), |share| format!("{:.0}%", share * 100.0));
            let line = match &progress.label {
                Some(label) => format!("{label} {share}"),
                None => share,
            };
            out.push(text(line));
        }
        BlockKind::Steps(steps) => {
            let lines: Vec<String> = steps
                .items
                .iter()
                .map(|item| {
                    let mark = match item.state {
                        StepState::Todo => "○",
                        StepState::Doing => "◐",
                        StepState::Done => "✓",
                        StepState::Failed => "✗",
                        StepState::Skipped => "–",
                    };
                    format!("{mark} {}", item.text)
                })
                .collect();
            out.push(text(lines.join("\n")));
        }
        BlockKind::Row(_) | BlockKind::Col(_) => {
            for child in &block.children {
                push_panel_block(child, out);
            }
        }
    }
}

/// Split Markdown at its chart, G6 and Mermaid fences: the text between them stays Markdown,
/// each fence becomes a figure placeholder.
///
/// Example: "# T\n\n```mermaid\ngraph LR\n```\n" -> [Md "# T\n\n", Figure mermaid].
fn push_markdown(source: &str, out: &mut Vec<NmkPanelBlock>) {
    let mut start = 0;
    for (event, range) in markdoc::parse::events_with_offsets(source) {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = &event else {
            continue;
        };
        let Some(kind) = figure_kind(info) else {
            continue;
        };
        if range.start < start {
            continue;
        }
        push_markdown_text(&source[start..range.start], out);
        out.push(NmkPanelBlock::Figure {
            kind: kind.to_owned(),
        });
        start = range.end;
    }
    push_markdown_text(&source[start..], out);
}

/// Append a Markdown piece unless it is blank. Example: "\n\n" -> nothing; "A" -> Md "A".
fn push_markdown_text(text: &str, out: &mut Vec<NmkPanelBlock>) {
    if !text.trim().is_empty() {
        out.push(NmkPanelBlock::Md {
            text: text.to_owned(),
        });
    }
}

/// The figure a fence draws on the desktop. Example: "chart" -> Some("chart"); "g6 x" ->
/// Some("g6"); "rust" -> None.
fn figure_kind(info: &str) -> Option<&'static str> {
    if crate::chart_block::is_chart_fence(info) {
        return Some("chart");
    }
    crate::diagram_block::DiagramLang::of_fence(info).map(crate::diagram_block::DiagramLang::name)
}
