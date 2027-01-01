//! The NMK page of the remote Web UI (docs/nmk-v2.md §7): the overview page, the NS tabs with their
//! tabs N / M / 文档 / 机器, the global 待确认 list grouped by NS, the workspace pause, and each NMK agent's
//! conversation, input and Live Panels, addressed by NMK agent id (`c-main`, `n1`, `m1`; K never).
//!
//! Handlers here only parse requests and forward them through the remote request -> drain path
//! (`controller/remote_nmk.rs` answers from memory or applies an [`NmkAction`]); the page data is
//! the shared view model ([`crate::nmk_view`]), shaped into JSON here off the drain.
use super::local_image::MAX_IMAGE_BYTES;
use super::nmk::Look;
use super::remote::{
    RemoteApiError, RemoteApiPayload, RemoteApiRequest, RemoteApiResult, RemoteApiState,
    RemoteImageStage, decode_remote_image, deliver_remote_image, dispatch_remote_api_request,
    dispatch_remote_api_request_once, json_payload, query_payload, remote_error_response,
    remote_internal_error, run_remote_agent_session_socket, stream_changed_snapshots,
};
use super::remote_board::{BoardFeed, PageBoard};
use super::terminal_host::TerminalRemoteKey;
use crate::data::{AppLanguage, WorkspaceActivity};
use crate::nmk_ledger::EnvironmentPause;
use crate::nmk_machines::Machines;
use crate::nmk_overview::Overview;
use crate::nmk_read::{Flight, Live, MRow};
use crate::nmk_tree::Level;
use crate::nmk_view::{DocKind, NLine, NmkAction, NmkView, NsView, QuestionView};
use crate::panel::model::{BlockBuffer, Panel, PanelBlock, WorkspacePanels};
use crate::panel::protocol::{BlockKind, StepState};
use crate::panel::sync::spec_with_rows;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use pulldown_cmark::{CodeBlockKind, Event, Tag};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
    /// NMK agent id, e.g. "c-main", "n1" or "m1".
    pub agent: String,
}

/// Text the user sends to an NMK agent.
#[derive(Debug, Clone, Deserialize)]
pub struct NmkAgentInput {
    /// 对外稳定 workspace id.
    pub workspace_id: String,
    /// NMK agent id, e.g. "n1".
    pub agent: String,
    /// The message, submitted as one line of input, e.g. "继续".
    pub text: String,
}

/// Query of the snapshot routes, e.g. `?workspace_id=abc`.
#[derive(Debug, Clone, Deserialize)]
struct NmkWorkspaceQuery {
    /// 对外稳定 workspace id.
    workspace_id: String,
}

/// Query of an agent's session WebSocket, e.g. `?workspace_id=abc&agent=n1&seek=4096`.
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
    /// The overview page of a workspace, by workspace id; the first one has its journal read.
    Overview(String),
    /// The test machines of a workspace, by workspace id; asking keeps them fresh.
    Machines(String),
    /// An action of an NS tab or the 待确认 list, e.g. a click on d155.
    Action(NmkWebAction),
    /// Text for an agent; an agent without a process is started first.
    Input(NmkAgentInput),
    /// One whitelisted key from the agent's session socket.
    Key(NmkAgentTarget, TerminalRemoteKey),
    /// One stage of an image for the agent.
    Image(NmkAgentTarget, RemoteImageStage),
    /// The session-file stream descriptor of a running agent.
    SessionSubscribe(NmkAgentTarget),
    /// What the agent does and its open panels, unless neither changed since the given state.
    Panels(NmkAgentTarget, Option<PanelState>),
    /// Whether an open panel of the agent shows the image file at this path.
    PanelImage(NmkAgentTarget, PathBuf),
    /// A read-only command (`GET /nmk/…`) in a workspace named by id, folder or path; None is the one
    /// the desktop shows.
    Look(Option<String>, Look),
}

/// NMK page data the drain returns.
pub enum NmkApiPayload {
    /// The page snapshot.
    Snapshot(NmkSnapshot),
    /// The overview page's model; None until the workspace's NMK view exists.
    Overview(Option<Arc<Overview>>),
    /// The test machines as last read.
    Machines(Arc<Machines>),
    /// An action was carried out; for one that opened a document's N, that N, e.g. Some("n3").
    Done(Option<String>),
    /// The agent's activity and panels with the state they were read at and the workspace they are in;
    /// None when unchanged.
    Panels(Option<(PanelState, PathBuf, NmkPanels)>),
    /// The image file is shown in a panel of the agent, so the page may have it.
    PanelImage(PathBuf),
    /// What a read-only command replied.
    Look(serde_json::Value),
}

/// What decides whether an agent page is current: the panel revision and the agent's activity,
/// e.g. (12, Busy).
pub type PanelState = (u64, WorkspaceActivity);

/// A click of the NMK page, e.g. `{"workspace_id":"abc","action":{"type":"pending","id":"d1"}}`.
#[derive(Debug, Clone, Deserialize)]
pub struct NmkWebAction {
    /// 对外稳定 workspace id.
    pub workspace_id: String,
    /// What the user did.
    pub action: NmkWebActionKind,
}

/// The NMK view actions the page may send; each maps to one [`NmkAction`].
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NmkWebActionKind {
    /// Click on the main dialogue of an NS, e.g. {"type":"open_ns","ns":"main"} -> it may be shown; a
    /// message to it starts it.
    OpenNs {
        /// NS ID, e.g. "main".
        ns: String,
    },
    /// Click on a document of tab N without an N yet, e.g. {"type":"open_node","ns":"main","node":
    /// "shop#p1/t1"} -> its N is created and runs; the reply names it.
    OpenNode {
        /// The NS whose tab was clicked, e.g. "main".
        ns: String,
        /// The document's spec ID.
        node: String,
    },
    /// Click on a 待确认 item, e.g. {"type":"pending","id":"d155"}.
    Pending {
        /// Question ID, e.g. "d155".
        id: String,
    },
    /// 「确认恢复」 of the halt banner.
    ResumePause,
    /// 「+ NS」, e.g. {"type":"new_ns","id":"search","label":"Search"}.
    NewNs {
        /// Its ID (letters, digits, -), e.g. "search".
        id: String,
        /// Its name; empty takes the ID.
        #[serde(default)]
        label: String,
    },
}

impl NmkWebActionKind {
    /// The runtime action, or why it is refused before reaching it.
    /// Example: Pending{"d1"} -> Ok(Pending("d1")); Pending{" "} -> Err("id must not be empty").
    pub fn into_action(self) -> Result<NmkAction, &'static str> {
        let filled = |text: String| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        match self {
            Self::OpenNs { ns } => filled(ns)
                .map(NmkAction::OpenNs)
                .ok_or("ns must not be empty"),
            Self::OpenNode { ns, node } => match (filled(ns), filled(node)) {
                (Some(ns), Some(node)) => Ok(NmkAction::OpenNode { ns, node }),
                _ => Err("ns and node must not be empty"),
            },
            Self::Pending { id } => filled(id)
                .map(NmkAction::Pending)
                .ok_or("id must not be empty"),
            Self::ResumePause => Ok(NmkAction::ResumePause),
            Self::NewNs { id, label } => filled(id)
                .map(|id| NmkAction::NewNs { id, label })
                .ok_or("id must not be empty"),
        }
    }
}

/// What the NMK page shows for one workspace: the shared view model (None until the workspace's
/// NMK view exists), turned into JSON by [`NmkSnapshot::json`] outside the drain.
#[derive(Clone)]
pub struct NmkSnapshot {
    /// 对外稳定 workspace id.
    pub workspace_id: String,
    /// Workspace display name, e.g. "shop".
    pub name: String,
    /// The UI language change states are worded in.
    pub language: AppLanguage,
    /// The view model, shared with the frontends' cache.
    pub view: Option<Arc<NmkView>>,
}

impl NmkSnapshot {
    /// The page JSON. Example: Main with c-main parked and d1 pending -> `{"workspace_id":…,
    /// "loading":false,"ns":[{"id":"main","main":"c-main",…}],"pending":[{"ns":"main",
    /// "items":[{"id":"d1",…}]}],"pause":null,…}`; no view yet -> `{"loading":true,"ns":[],…}`.
    pub fn json(&self) -> String {
        let view = self.view.as_deref();
        let page = PageJson {
            workspace_id: &self.workspace_id,
            name: &self.name,
            loading: view.is_none(),
            pause: view.and_then(|view| view.pause.as_ref()),
            ns: view.map_or_else(Vec::new, |view| {
                view.ns
                    .iter()
                    .map(|ns| ns_json(view, ns, self.language))
                    .collect()
            }),
            pending: view.map_or_else(Vec::new, |view| {
                view.pending_groups()
                    .map(|ns| PendingGroupJson {
                        ns: &ns.id,
                        label: &ns.label,
                        main: &ns.main,
                        items: &ns.pending,
                    })
                    .collect()
            }),
            statuses: view.map(|view| &view.statuses),
        };
        serde_json::to_string(&page).unwrap_or_default()
    }
}

/// The page JSON of [`NmkSnapshot::json`].
#[derive(Serialize)]
struct PageJson<'a> {
    /// 对外稳定 workspace id.
    workspace_id: &'a str,
    /// Workspace display name.
    name: &'a str,
    /// The workspace's NMK view is not ready yet.
    loading: bool,
    /// The workspace pause waiting for 「确认恢复」.
    pause: Option<&'a EnvironmentPause>,
    /// The NS: Main first.
    ns: Vec<NsJson<'a>>,
    /// The global 待确认 list grouped by NS (NS with none left out).
    pending: Vec<PendingGroupJson<'a>>,
    /// Launch failures and exit statuses by agent ID, e.g. {"n1": "exit 1"}.
    statuses: Option<&'a BTreeMap<String, String>>,
}

/// One NS with its tabs N / M / 文档.
#[derive(Serialize)]
struct NsJson<'a> {
    /// NS ID, e.g. "main".
    id: &'a str,
    /// Its name, e.g. "Main".
    label: &'a str,
    /// Its main dialogue's agent ID, e.g. "c-main".
    main: &'a str,
    /// That main dialogue's process.
    main_live: Live,
    /// Its pending questions, oldest first (the row's count).
    pending: &'a [QuestionView],
    /// Its open changes (the row's count).
    in_flight: Vec<FlightJson<'a>>,
    /// Every line of tab N, the finished ones too, marked with how it starts
    /// ([`NmkView::n_lines_all`]); the page folds them.
    n: Vec<NLine>,
    /// Tab M.
    m: Vec<MJson<'a>>,
    /// 文档's unfinished document tree in preorder.
    tree: Vec<TreeJson<'a>>,
    /// One of its M is 停摆.
    stall: bool,
    /// One of its M is marked 疑似空转.
    spin: bool,
    /// Pending "which M" questions.
    route: usize,
    /// What the user has to see to by agent ID, e.g. {"m1": ["没有 git 身份：…"]}.
    notes: &'a BTreeMap<String, Vec<String>>,
}

/// One 待确认 group of the global list.
#[derive(Serialize)]
struct PendingGroupJson<'a> {
    /// NS ID, e.g. "main".
    ns: &'a str,
    /// Its name.
    label: &'a str,
    /// Its main dialogue, where a click lands, e.g. "c-main".
    main: &'a str,
    /// Its pending questions, oldest first.
    items: &'a [QuestionView],
}

/// One change with its state in the user's words.
#[derive(Serialize)]
struct FlightJson<'a> {
    /// The change as the reads list it.
    #[serde(flatten)]
    flight: &'a Flight,
    /// Its state worded, e.g. "开发中".
    state_text: String,
}

/// One M of tab M; its declared K are only counted (the page never shows K).
#[derive(Serialize)]
struct MJson<'a> {
    /// Agent ID, e.g. "m1".
    id: &'a str,
    /// Its name.
    label: &'a str,
    /// Its process.
    live: Live,
    /// Its Main stopped it.
    stopped_by_main: bool,
    /// Declared K, e.g. 2.
    ks: usize,
    /// Its unread mail.
    unread: usize,
    /// Its open changes.
    flights: Vec<FlightJson<'a>>,
    /// 停摆.
    stall: bool,
    /// 有在途变更没人做.
    idle_unclaimed: bool,
}

/// One row of 文档's document tree.
#[derive(Serialize)]
struct TreeJson<'a> {
    /// Spec ID, e.g. "shop#p1/t1/a1b2c3"; "shop docs" for a `docs/` folder, "shop docs/a.md" for a
    /// file in it.
    node: String,
    /// Title.
    title: String,
    /// Level of its node; None for a `docs/` folder and its files.
    level: Option<Level>,
    /// Indent level.
    depth: usize,
    /// A `↗` row (a referenced part of another repository).
    reference: bool,
    /// The M its document changes go to, e.g. Some("m1").
    owner: Option<&'a str>,
    /// Open changes on it and under it, e.g. 2.
    open: usize,
    /// It is marked 「没有 M」 ([`crate::nmk_tree::Row::marks_no_m`]).
    no_m: bool,
    /// Steps without an M are on or under it: folded, it is marked too.
    no_m_below: bool,
}

/// One NS in page form. Example: Main with m1 (k13 on c3) -> {m: [{id: "m1", ks: 1, flights:
/// [c3 "开发中"]}], …}.
fn ns_json<'a>(view: &'a NmkView, ns: &'a NsView, language: AppLanguage) -> NsJson<'a> {
    let flights = |flights: &'a [Flight]| -> Vec<FlightJson<'a>> {
        flights
            .iter()
            .map(|flight| FlightJson {
                state_text: flight.state.text(language),
                flight,
            })
            .collect()
    };
    let m = |row: &'a MRow| MJson {
        id: &row.id,
        label: &row.label,
        live: row.live,
        stopped_by_main: row.stopped_by_main,
        ks: row.ks.len(),
        unread: row.unread,
        flights: flights(&row.flights),
        stall: row.stall,
        idle_unclaimed: row.idle_unclaimed,
    };
    let tree = view
        .doc_lines_all(ns)
        .into_iter()
        .map(|line| {
            let row = match line.kind {
                DocKind::Node(at) => Some(&view.tree[at]),
                DocKind::Folder | DocKind::File(_) => None,
            };
            TreeJson {
                node: line.key,
                title: line.title,
                level: row.map(|row| row.level),
                depth: line.depth,
                reference: row.is_some_and(|row| row.reference),
                owner: row
                    .and_then(|row| row.owner.as_ref())
                    .map(|owner| owner.m.as_str()),
                open: row.map_or(0, |row| row.flights.len() + row.in_flight_below),
                no_m: row.is_some_and(|row| row.marks_no_m(None)),
                no_m_below: row.is_some_and(|row| row.without_m > 0),
            }
        })
        .collect();
    NsJson {
        id: &ns.id,
        label: &ns.label,
        main: &ns.main,
        main_live: ns.main_live,
        pending: &ns.pending,
        in_flight: flights(&ns.in_flight),
        n: view.n_lines_all(ns, language),
        m: ns.m.iter().map(m).collect(),
        tree,
        stall: ns.stall,
        spin: ns.spin,
        route: ns.route,
        notes: &ns.notes,
    }
}

/// What one agent does and its open Live Panels.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NmkPanels {
    /// What it does, e.g. Busy; Unknown without a process.
    pub activity: WorkspaceActivity,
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
    /// A figure the page draws itself with the library its source is written for.
    Figure {
        /// What it is: "chart" (AntV G2), "g6", "mermaid" or "image".
        kind: String,
        /// What it is drawn from: a chart's spec with its rows and a g6 fence as JSON, a mermaid
        /// fence's text, the path of an image file ("" while it is not there yet).
        source: String,
    },
    /// A drawing board as it is written. It never leaves gsdv: [`BoardFeed`] makes a [`Self::Board`]
    /// of it, and it cannot be serialised.
    #[serde(skip)]
    Drawing {
        /// The fence's info string, e.g. "svg".
        info: String,
        /// What is in the fence.
        source: String,
    },
    /// A drawing board in the form the page shows.
    Board {
        /// The drawing and the way there from the version before.
        #[serde(flatten)]
        board: PageBoard,
    },
}

/// Routes of the NMK page, merged into the remote router.
///
/// Example: `GET /api/nmk?workspace_id=abc` -> the page snapshot.
pub(super) fn nmk_routes() -> Router<RemoteApiState> {
    Router::new()
        .route("/api/nmk", get(nmk_snapshot_handler))
        .route("/api/nmk/ws", get(nmk_snapshot_ws_handler))
        .route("/api/nmk/overview", get(nmk_overview_handler))
        .route("/api/nmk/overview/ws", get(nmk_overview_ws_handler))
        .route("/api/nmk/machines/ws", get(nmk_machines_ws_handler))
        .route("/api/nmk/action", post(nmk_action_handler))
        .route("/api/nmk/agent/input", post(nmk_agent_input_handler))
        .route("/api/nmk/agent/image", post(nmk_agent_image_handler))
        .route(
            "/api/nmk/agent/session/ws",
            get(nmk_agent_session_ws_handler),
        )
        .route("/api/nmk/agent/panel/ws", get(nmk_agent_panel_ws_handler))
        .route(
            "/api/nmk/agent/panel/image",
            get(nmk_agent_panel_image_handler),
        )
}

/// Converts NMK page data into an HTTP response; panels are WebSocket-only.
///
/// Example: Snapshot(..) -> 200 with its JSON.
pub(super) fn nmk_payload_response(payload: NmkApiPayload) -> axum::response::Response {
    match payload {
        NmkApiPayload::Snapshot(snapshot) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            snapshot.json(),
        )
            .into_response(),
        NmkApiPayload::Overview(overview) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            overview_json(overview.as_deref()),
        )
            .into_response(),
        NmkApiPayload::Done(agent) => {
            Json(serde_json::json!({"ok": true, "agent": agent})).into_response()
        }
        NmkApiPayload::Machines(_)
        | NmkApiPayload::Panels(_)
        | NmkApiPayload::PanelImage(_)
        | NmkApiPayload::Look(_) => {
            remote_error_response(remote_internal_error("not an answer of this route"))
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
/// Example: `?workspace_id=abc` -> `{"ns":[…],"pending":[…],"pause":null,…}`.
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
            Some(snapshot.json())
        })
    })
}

/// The overview page as JSON, times in Unix ms; `{"ns":[]}` before the NMK view exists. Example:
/// `{"ns":[{"id":"main","you":1,"stuck":0,"done":12,"steps":18,"rows":[{"key":"c12",…}]}]}`.
fn overview_json(overview: Option<&Overview>) -> String {
    match overview {
        Some(overview) => serde_json::to_string(overview),
        None => serde_json::to_string(&Overview::default()),
    }
    .unwrap_or_default()
}

/// Handles `GET /api/nmk/overview`.
///
/// Example: `?workspace_id=abc` -> [`overview_json`].
async fn nmk_overview_handler(
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkWorkspaceQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let request = NmkApiRequest::Overview(query.workspace_id);
    dispatch_remote_api_request(state, RemoteApiRequest::Nmk(request)).await
}

/// Handles `GET /api/nmk/overview/ws`: the overview, then again each time it changed. Time going
/// on is no change: the page moves its own now line.
///
/// Example: c14's `--cmd` starts -> one more frame.
async fn nmk_overview_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkWorkspaceQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let request = RemoteApiRequest::Nmk(NmkApiRequest::Overview(query.workspace_id));
    // The model last sent with its JSON: an unchanged one is not written out again.
    let sent: std::sync::Mutex<Option<(Arc<Overview>, String)>> = Default::default();
    ws.on_upgrade(|socket| {
        stream_changed_snapshots(socket, state, request, move |result| {
            let RemoteApiResult::Ok(RemoteApiPayload::Nmk(NmkApiPayload::Overview(overview))) =
                result
            else {
                return None;
            };
            let Some(overview) = overview else {
                return Some(overview_json(None));
            };
            let mut sent = sent.lock().ok()?;
            if let Some((last, json)) = &*sent
                && Arc::ptr_eq(last, &overview)
            {
                return Some(json.clone());
            }
            let json = overview_json(Some(&overview));
            *sent = Some((overview, json.clone()));
            Some(json)
        })
    })
}

/// Handles `GET /api/nmk/machines/ws`: the test machines, then again each time they changed; gsdv reads
/// them about each second while such a socket is open.
///
/// Example: m1/k4 leases lab1 -> one more frame with its holder.
async fn nmk_machines_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkWorkspaceQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let request = RemoteApiRequest::Nmk(NmkApiRequest::Machines(query.workspace_id));
    ws.on_upgrade(|socket| {
        stream_changed_snapshots(socket, state, request, |result| match result {
            RemoteApiResult::Ok(RemoteApiPayload::Nmk(NmkApiPayload::Machines(machines))) => {
                serde_json::to_string(&*machines).ok()
            }
            _ => None,
        })
    })
}

/// Handles `POST /api/nmk/action`: the drain applies it and answers with the runtime's result;
/// its effect shows in the next snapshot.
///
/// Example: `{"workspace_id":"abc","action":{"type":"pending","id":"d1"}}` -> `{"ok":true,
/// "agent":null}`;
/// d1 answered already -> 409 `{"error":{"code":"nmk_action_refused","message":"d1: …"}}`.
async fn nmk_action_handler(
    State(state): State<RemoteApiState>,
    payload: Result<Json<NmkWebAction>, JsonRejection>,
) -> axum::response::Response {
    let action = match json_payload(payload) {
        Ok(action) => action,
        Err(response) => return response,
    };
    dispatch_remote_api_request(state, RemoteApiRequest::Nmk(NmkApiRequest::Action(action))).await
}

/// Handles `POST /api/nmk/agent/input`.
///
/// Example: `{"workspace_id":"abc","agent":"n1","text":"继续"}` -> `{"ok":true}`.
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

/// Handles `POST /api/nmk/agent/image` the way the Agent page's image route does.
///
/// Example: a PNG for n1 -> clipboard image, paste key and submit in n1's terminal.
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
/// Example: n1 running -> session_reset, then JSONL ranges.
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
/// Example: n1 stopped, the user sends text -> n1 starts -> session_reset follows.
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

/// Handles `GET /api/nmk/agent/panel/ws`: what the agent does and its open panels, then again
/// each time either changed.
///
/// Example: n1 updates its panel -> one `{"activity":"busy","panels":[…]}` frame.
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

/// The image file one of the agent's open panels shows: `GET /api/nmk/agent/panel/image`.
#[derive(Debug, Clone, Deserialize)]
struct NmkPanelImageQuery {
    /// 对外稳定 workspace id.
    workspace_id: String,
    /// Agent ID, e.g. "n1".
    agent: String,
    /// The figure's `source`, e.g. "/w/shot.png".
    path: PathBuf,
}

/// Handles `GET /api/nmk/agent/panel/image`: only a file an open panel of the agent shows, and only
/// when its bytes are an image. Example: ("n1", "/w/shot.png") shown by n1 -> its bytes as
/// image/png; "/etc/passwd" -> 404.
async fn nmk_agent_panel_image_handler(
    State(state): State<RemoteApiState>,
    query: Result<Query<NmkPanelImageQuery>, QueryRejection>,
) -> axum::response::Response {
    let query = match query_payload(query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let target = NmkAgentTarget {
        workspace_id: query.workspace_id,
        agent: query.agent,
    };
    let request = RemoteApiRequest::Nmk(NmkApiRequest::PanelImage(target, query.path));
    let RemoteApiResult::Ok(RemoteApiPayload::Nmk(NmkApiPayload::PanelImage(path))) =
        dispatch_remote_api_request_once(state, request).await
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match panel_image(&path).await {
        Some((mime, bytes)) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// An image file with its type, told by its first bytes. Example: shot.png -> ("image/png", …); a
/// text file or one above [`MAX_IMAGE_BYTES`] -> None.
async fn panel_image(path: &Path) -> Option<(&'static str, Vec<u8>)> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    let mime = match image::guess_format(&bytes).ok()? {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Gif => "image/gif",
        image::ImageFormat::WebP => "image/webp",
        _ => return None,
    };
    Some((mime, bytes))
}

/// Whether an open panel `agent` wrote shows the image at `path`. Example: n1's "report" with
/// /w/shot.png -> (…, "n1", "/w/shot.png") true, (…, "n2", …) false.
pub fn nmk_panel_shows(panels: Option<&WorkspacePanels>, agent: &str, path: &Path) -> bool {
    /// Whether the block or one inside it is that image.
    fn shows(block: &PanelBlock, path: &Path) -> bool {
        block.image_path.as_deref() == Some(path)
            || block.children.iter().any(|child| shows(child, path))
    }
    agent_panels(panels, agent).any(|panel| panel.blocks.iter().any(|block| shows(block, path)))
}

/// The open panels `agent`'s terminal wrote, in panel order. Example: "report" of agent:n1, "n1" ->
/// ["report"]; "n2" -> [].
fn agent_panels<'a>(
    panels: Option<&'a WorkspacePanels>,
    agent: &str,
) -> impl Iterator<Item = &'a Panel> {
    let terminal = format!("agent:{agent}");
    panels
        .map(WorkspacePanels::panels)
        .unwrap_or_default()
        .iter()
        .filter(move |panel| panel.terminal.as_deref() == Some(terminal.as_str()))
}

/// Polls the agent's activity and panels and sends them when their content changed.
///
/// Example: state unchanged -> the drain answers None and nothing is built or sent.
async fn run_nmk_panel_socket(
    mut socket: WebSocket,
    state: RemoteApiState,
    target: NmkAgentTarget,
) {
    let mut interval = tokio::time::interval(NMK_PANEL_POLL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut since = None;
    let mut last = None;
    let mut boards = BoardFeed::default();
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
                let Some((state, workspace, panels)) = panels else {
                    continue;
                };
                since = Some(state);
                if last.as_ref() == Some(&panels) {
                    continue;
                }
                last = Some(panels.clone());
                // Drawings are parsed here, on a thread of their own.
                let filled = crate::task::spawn_blocking(move || {
                    let mut panels = panels;
                    boards.fill(&mut panels, &workspace);
                    (boards, serde_json::to_string(&panels))
                });
                let Ok((back, Ok(payload))) = filled.await else {
                    break;
                };
                boards = back;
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

/// What `agent` does and the open panels its terminal wrote, in panel order.
///
/// Example: (panels with "report" written by agent:n1, "n1", Busy) -> one NmkPanel "report";
/// ("n2") -> none.
pub fn nmk_panels(
    panels: Option<&WorkspacePanels>,
    agent: &str,
    activity: WorkspaceActivity,
) -> NmkPanels {
    let panels = agent_panels(panels, agent)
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
    NmkPanels { activity, panels }
}

/// Append one model block in page form; a row or column appends its children in order.
///
/// Example: md "A\n```chart\n{}\n```\nB" -> [Md "A", Figure chart "{}", Md "B"].
fn push_panel_block(block: &PanelBlock, out: &mut Vec<NmkPanelBlock>) {
    let text = |text: String| NmkPanelBlock::Text { text };
    match &block.kind {
        BlockKind::Md(md) => {
            let source = block.file_text.as_deref().unwrap_or(&md.text);
            push_markdown(source, out);
        }
        BlockKind::Chart(chart) => {
            let rows = match &block.buffer {
                BlockBuffer::Chart(rows) => rows.rows.iter().cloned().collect(),
                _ => Vec::new(),
            };
            out.push(NmkPanelBlock::Figure {
                kind: "chart".to_owned(),
                source: spec_with_rows(&chart.spec, rows.into_iter()).to_string(),
            });
        }
        BlockKind::Image(_) => out.push(NmkPanelBlock::Figure {
            kind: "image".to_owned(),
            source: block
                .image_path
                .as_ref()
                .map_or_else(String::new, |path| path.display().to_string()),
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

/// Split Markdown at its chart, G6, Mermaid and drawing fences: the text between them stays Markdown,
/// each fence becomes a figure or a drawing with its text.
///
/// Example: "# T\n\n```mermaid\ngraph LR\n```\n" -> [Md "# T\n\n", Figure mermaid "graph LR\n"].
fn push_markdown(source: &str, out: &mut Vec<NmkPanelBlock>) {
    let mut start = 0;
    let mut events = markdoc::parse::events_with_offsets(source).into_iter();
    while let Some((event, range)) = events.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = &event else {
            continue;
        };
        let board = markdoc::svg::is_svg_fence(info).then(|| info.to_string());
        let kind = figure_kind(info);
        if board.is_none() && kind.is_none() {
            continue;
        }
        if range.start < start {
            continue;
        }
        push_markdown_text(&source[start..range.start], out);
        let mut body = String::new();
        for (event, _) in events.by_ref() {
            match event {
                Event::Text(text) => body.push_str(&text),
                _ => break,
            }
        }
        out.push(match board {
            Some(info) => NmkPanelBlock::Drawing { info, source: body },
            None => NmkPanelBlock::Figure {
                kind: kind.unwrap_or_default().to_owned(),
                source: body,
            },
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
