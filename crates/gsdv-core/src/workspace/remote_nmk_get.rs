//! `GET /nmk/<command>`: every read-only `gsdv nmk` command as JSON for a browser or a script, with the
//! words of the command line: `/nmk/changes?m=m1&state=all` is `gsdv nmk --json changes --m m1 --state
//! all`. A command that changes something has no address: a link or a browser's preload could run it.
use super::nmk::{Look, Texts, What};
use super::remote::{
    RemoteApiPayload, RemoteApiRequest, RemoteApiResult, RemoteApiState,
    dispatch_remote_api_request_once,
};
use super::remote_nmk::{NmkApiPayload, NmkApiRequest};
use crate::nmk_cli;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};

/// One command: how it is asked for here and what it gives.
struct Page {
    /// The command, e.g. "changes", or "doc", which is none.
    verb: &'static str,
    /// An address to try, after `/nmk/`, e.g. "changes?state=all".
    example: &'static str,
    /// What it shows.
    what: &'static str,
}

/// Every command with an address. Example: `/nmk` lists them.
const PAGES: [Page; 15] = [
    page(
        "status",
        "status?all=1",
        "各 NS、N、M：在不在跑、未读、在途变更",
    ),
    page(
        "todo",
        "todo?all=1",
        "没开工、在等、没有 M 的 step 和在途变更",
    ),
    page(
        "changes",
        "changes?state=all",
        "变更列表；?ns= ?m= ?n= ?state=open|landed|all",
    ),
    page("change", "change/c1", "一个变更的全部"),
    page(
        "docs",
        "docs?all=1",
        "文档树和归属；/docs/仓库%23p1/t1 只看一份",
    ),
    page(
        "doc",
        "doc",
        "文档正文：不带编号是这个 NS 的全部；/doc/仓库%23p1/t1 只要一份（哪级都行），?below=1 连同下面的，?file=x.md 是它 docs/ 里的文件",
    ),
    page(
        "questions",
        "questions?all=1",
        "待确认；?mine=1 ?all=1（含答完的）",
    ),
    page("question", "question/d1", "一个问题的全部"),
    page(
        "log",
        "log?n=50",
        "操作流水；/log/c1 只看一个变更，?agent=m1 只看一个 agent",
    ),
    page("overview", "overview", "整个工作区的概览（Markdown）"),
    page(
        "inbox",
        "inbox?agent=m1",
        "M 还没读的信，看了不算已读；?as=k13 看它的 K",
    ),
    page(
        "declarations",
        "declarations?agent=m1",
        "M 的每个 K 在做哪些变更",
    ),
    page(
        "history",
        "history?agent=n1",
        "换供应商前的上一段对话；?before=N 往前翻",
    ),
    page(
        "rules",
        "rules?agent=m1",
        "这个 agent 的规则；?as=k13 是 K 的",
    ),
    page("whoami", "whoami?agent=n1", "这个 agent 是谁"),
];

/// A row of [`PAGES`].
const fn page(verb: &'static str, example: &'static str, what: &'static str) -> Page {
    Page {
        verb,
        example,
        what,
    }
}

/// The routes, merged into the remote router. Example: `GET /nmk/change/c34`.
pub(super) fn routes() -> Router<RemoteApiState> {
    Router::new()
        .route("/nmk", get(index))
        .route("/nmk/", get(index))
        .route("/nmk/{*command}", get(read))
}

/// `text` without the name of this program: the commands stand alone, in a sentence it is 「系统」, in a
/// name or path "nmk". Example: "gsdv 自动验收，见 `gsdv nmk log`、~/.gsdv/x" -> "系统 自动验收，见 `nmk
/// log`、~/.nmk/x".
fn unnamed(text: &str) -> String {
    let text = text
        .replace("\"${GSDV_BIN:-gsdv}\" nmk", "nmk")
        .replace("gsdv nmk", "nmk");
    let lower = text.to_ascii_lowercase();
    let joins = |c: char| c.is_ascii_alphanumeric() || "_-./#:".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (at, name) in lower.match_indices("gsdv") {
        let (before, after) = (&text[..at], &text[at + name.len()..]);
        out.push_str(&text[from..at]);
        out.push_str(match text[at..].starts_with('G') {
            _ if !before.ends_with(joins) && !after.starts_with(joins) => "系统",
            true => "NMK",
            false => "nmk",
        });
        from = at + name.len();
    }
    out + &text[from..]
}

/// `value` with [`unnamed`] texts and keys. Example: {"path": "gsdv-spec/x.md"} -> {"path":
/// "nmk-spec/x.md"}.
fn unnamed_value(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(unnamed(text)),
        Value::Array(all) => all.iter().map(unnamed_value).collect(),
        Value::Object(map) => {
            let pairs = map.iter();
            pairs
                .map(|(key, value)| (unnamed(key), unnamed_value(value)))
                .collect()
        }
        other => other.clone(),
    }
}

/// `value` as JSON a person can read, without this program's name. Example: {"a": 1} -> "{\n  \"a\":
/// 1\n}".
fn json(status: StatusCode, value: &Value) -> Response {
    let text = serde_json::to_string_pretty(&unnamed_value(value)).unwrap_or_default();
    let headers = [
        (header::CONTENT_TYPE, "application/json; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (status, headers, text + "\n").into_response()
}

/// `GET /nmk`: every address with what it shows. Example: asked at lab1:20050 -> [{"url":
/// "http://lab1:20050/nmk/status?all=1", …}, …].
async fn index(headers: HeaderMap) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let base = host.map_or_else(String::new, |host| format!("http://{host}"));
    let pages: Vec<Value> = PAGES
        .iter()
        .map(|page| json!({"url": format!("{base}/nmk/{}", page.example), "what": page.what}))
        .collect();
    let common = "?ws= 工作区的目录名，不写是正在显示的那个；?ns= 哪个 NS，不写也是正在显示的那个；参数和 gsdv nmk 的一样";
    json(StatusCode::OK, &json!({"pages": pages, "common": common}))
}

/// `GET /nmk/<command>`. Example: `/nmk/changes?m=m1` -> the open changes of m1; `/nmk/cancel/c1` ->
/// 404 with the addresses there are.
async fn read(
    State(state): State<RemoteApiState>,
    Path(command): Path<String>,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    let refused = |status, code: &str, message: String| {
        json(
            status,
            &json!({"error": {"code": code, "message": message}}),
        )
    };
    let (workspace, look) = match look(&command, query) {
        Ok(found) => found,
        Err((status, message)) => return refused(status, "nmk_bad_read", message),
    };
    let request = RemoteApiRequest::Nmk(NmkApiRequest::Look(workspace, look));
    match dispatch_remote_api_request_once(state, request).await {
        RemoteApiResult::Ok(RemoteApiPayload::Nmk(NmkApiPayload::Look(value))) => {
            json(StatusCode::OK, &value)
        }
        RemoteApiResult::Err(error) => refused(error.status, error.code, error.message),
        RemoteApiResult::Ok(_) => refused(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "not an answer of this address".to_owned(),
        ),
    }
}

/// What an address asks for of the documents' texts. Example: (Some("shop#p1/t1"), [("below", "1")]) ->
/// that task and its steps; (None, [("ns", "main")]) -> all of NS main.
fn texts(
    node: Option<&str>,
    query: Vec<(String, String)>,
) -> Result<(Option<String>, Look), (StatusCode, String)> {
    let (mut workspace, mut ns) = (None, None);
    let mut ask = Texts {
        node: node.map(str::to_owned),
        ..Texts::default()
    };
    for (key, value) in query {
        match key.as_str() {
            "ws" => workspace = Some(value),
            "ns" => ns = Some(value),
            "below" => ask.below = !["0", "false"].contains(&value.as_str()),
            "file" => ask.file = Some(value),
            _ => {
                let message = format!("no parameter {key:?}; there are ws, ns, below, file");
                return Err((StatusCode::BAD_REQUEST, message));
            }
        }
    }
    let look = Look {
        ns,
        agent: None,
        k: None,
        what: What::Texts(ask),
    };
    Ok((workspace, look))
}

/// What an address asks for: the workspace, and the command with whose eyes it looks. Example:
/// ("log/c34", [("n", "20")]) -> (None, {command: Log {change: c34, limit: 20}}); ("inbox",
/// [("agent", "m1"), ("as", "k13")]) -> (None, {agent: m1, k: k13, command: Inbox}).
fn look(
    path: &str,
    query: Vec<(String, String)>,
) -> Result<(Option<String>, Look), (StatusCode, String)> {
    let (verb, rest) = match path.trim_end_matches('/').split_once('/') {
        Some((verb, rest)) => (verb, Some(rest)),
        None => (path.trim_end_matches('/'), None),
    };
    if !PAGES.iter().any(|page| page.verb == verb) {
        let all: Vec<&str> = PAGES.iter().map(|page| page.verb).collect();
        let message = format!(
            "no page {verb:?}; there are {}. What changes something runs only as `gsdv nmk`",
            all.join(", ")
        );
        return Err((StatusCode::NOT_FOUND, message));
    }
    if verb == "doc" {
        return texts(rest, query);
    }
    // Whose own things these show; `log` filters by its agent instead.
    let own = ["inbox", "declarations", "history", "rules", "whoami"].contains(&verb);
    let by_ns = ["status", "todo", "changes", "docs", "questions"].contains(&verb);
    let (mut workspace, mut ns, mut agent, mut k) = (None, None, None, None);
    let mut args: Vec<String> = [Some(verb), rest]
        .into_iter()
        .flatten()
        .map(str::to_owned)
        .collect();
    for (key, value) in query {
        match key.as_str() {
            "ws" => workspace = Some(value),
            "as" => k = Some(value),
            "agent" if own => agent = Some(value),
            "ns" => {
                if by_ns {
                    args.extend(["--ns".to_owned(), value.clone()]);
                }
                ns = Some(value);
            }
            "all" | "mine" => {
                if !["0", "false"].contains(&value.as_str()) {
                    args.push(format!("--{key}"));
                }
            }
            "n" if verb == "log" => args.extend(["-n".to_owned(), value]),
            _ => args.extend([format!("--{key}"), value]),
        }
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let command =
        nmk_cli::parse(&args).map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
    let look = Look {
        ns,
        agent,
        k,
        what: What::Command(command),
    };
    Ok((workspace, look))
}
