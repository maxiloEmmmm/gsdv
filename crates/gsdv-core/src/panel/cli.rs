//! `gsdv panel open|set|append|status|close|send`：单次面板操作，不需要常驻进程。

use super::client;
use super::protocol::{PanelLayout, parse_events};
use serde_json::{Map, Value, json};
use std::io::{IsTerminal, Read};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

const USAGE: &str = "usage:
  gsdv panel open   --id ID [--title T] [--layout right|bottom|modal|auto] [--md TEXT | --md-file FILE]
  gsdv panel set    --id ID --block B [--md TEXT] [--md-file FILE] [--value V] [--label L] [--tone good|bad|neutral] [--json OBJ] [--replace]
  gsdv panel append --id ID --block B [--rows JSON] [--line TEXT]... [--text TEXT]
  gsdv panel status --id ID --state running|ok|failed [--text T]
  gsdv panel close  --id ID
  gsdv panel save   --id ID [--repo REPO] [--uuid UUID]
                    (keep the panel as it is now in REPO's gsdv-spec/.panels for documents to refer
                    to, and print the reference `panel:UUID`; a UUID used before is overwritten;
                    only when the user asked for it)
  gsdv panel send   [--id ID] JSON|-        (raw event object or array; `-` reads stdin)
  gsdv panel viewport --id ID                (print the panel's visible size; changes nothing)

Inside gsdv every command prints the target panel's visible size as
`panel ID viewport: WxH px` (8 px = 1 terminal column, 16 px = 1 row).";

/// 解析出的单次操作：默认面板 id + 事件。
#[derive(Debug, Clone, PartialEq)]
pub struct PanelCommand {
    pub panel: String,
    pub events: Vec<Value>,
}

/// 解析 `gsdv panel …` 参数（不含 `panel`）。
pub fn parse_panel_args<I>(
    args: I,
    stdin: impl FnOnce() -> Result<String, String>,
) -> Result<PanelCommand, String>
where
    I: IntoIterator<Item = String>,
{
    let mut args = args.into_iter();
    let Some(action) = args.next() else {
        return Err(USAGE.to_string());
    };
    let mut id = None;
    let mut fields = Map::new();
    let mut block = None;
    let mut lines = Vec::new();
    let mut raw = None;
    let mut replace = false;
    let mut md_file = None;
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--id" => id = Some(value("--id")?),
            "--block" => block = Some(value("--block")?),
            "--title" => {
                fields.insert("title".into(), Value::String(value("--title")?));
            }
            "--layout" => {
                let layout = value("--layout")?;
                PanelLayout::parse(&layout).map_err(|error| error.0)?;
                fields.insert("layout".into(), Value::String(layout));
            }
            "--md" => {
                fields.insert("text".into(), Value::String(value("--md")?));
            }
            "--md-file" => md_file = Some(value("--md-file")?),
            "--value" => {
                let text = value("--value")?;
                let parsed = serde_json::from_str::<Value>(&text)
                    .ok()
                    .filter(|value| value.is_number() || value.is_null())
                    .unwrap_or(Value::String(text));
                fields.insert("value".into(), parsed);
            }
            "--label" => {
                fields.insert("label".into(), Value::String(value("--label")?));
            }
            "--tone" => {
                fields.insert("tone".into(), Value::String(value("--tone")?));
            }
            "--repo" => {
                fields.insert("repo".into(), Value::String(value("--repo")?));
            }
            "--uuid" => {
                fields.insert("uuid".into(), Value::String(value("--uuid")?));
            }
            "--state" => {
                fields.insert("state".into(), Value::String(value("--state")?));
            }
            "--text" => {
                fields.insert("text".into(), Value::String(value("--text")?));
            }
            "--line" => lines.push(Value::String(value("--line")?)),
            "--rows" => {
                let text = value("--rows")?;
                let rows = serde_json::from_str::<Value>(&text)
                    .map_err(|error| format!("--rows is not valid JSON: {error}"))?;
                fields.insert("rows".into(), rows);
            }
            "--json" => {
                let text = value("--json")?;
                match serde_json::from_str::<Value>(&text) {
                    Ok(Value::Object(object)) => fields.extend(object),
                    Ok(_) => return Err("--json must be a JSON object".into()),
                    Err(error) => return Err(format!("--json is not valid JSON: {error}")),
                }
            }
            "--replace" => replace = true,
            "-h" | "--help" => return Err(USAGE.to_string()),
            other if action == "send" && raw.is_none() && !other.starts_with("--") => {
                raw = Some(other.to_string());
            }
            other => return Err(format!("unknown panel option `{other}`\n{USAGE}")),
        }
    }
    if let Some(file) = md_file {
        fields.insert(
            "file".into(),
            Value::String(client::absolute_path(Path::new(&file))),
        );
    }
    let require_id = |id: Option<String>| id.ok_or_else(|| format!("missing --id\n{USAGE}"));
    let require_block =
        |block: Option<String>| block.ok_or_else(|| format!("missing --block\n{USAGE}"));
    let events = match action.as_str() {
        "open" | "layout" => {
            let mut event = json!({"op": "layout"});
            for key in ["title", "layout"] {
                if let Some(value) = fields.remove(key) {
                    event[key] = value;
                }
            }
            let has_md = fields.contains_key("text") || fields.contains_key("file");
            if has_md {
                let mut md =
                    json!({"id": block.clone().unwrap_or_else(|| "md".into()), "type": "md"});
                for key in ["text", "file"] {
                    if let Some(value) = fields.remove(key) {
                        md[key] = value;
                    }
                }
                event["blocks"] = json!([md]);
            }
            vec![event]
        }
        "set" => {
            let block = require_block(block)?;
            if fields.is_empty() {
                return Err(format!("set: nothing to set\n{USAGE}"));
            }
            let mut event = json!({"op": "set", "id": block});
            if replace {
                event["replace"] = Value::Bool(true);
            }
            if let Value::Object(object) = &mut event {
                object.extend(fields);
            }
            vec![event]
        }
        "append" => {
            let block = require_block(block)?;
            let mut event = json!({"op": "append", "id": block});
            if !lines.is_empty() {
                event["lines"] = Value::Array(lines);
            }
            if let Value::Object(object) = &mut event {
                object.extend(fields);
            }
            vec![event]
        }
        "status" => {
            let mut event = json!({"op": "status"});
            if let Value::Object(object) = &mut event {
                object.extend(fields);
            }
            vec![event]
        }
        "close" => vec![json!({"op": "close"})],
        "save" => {
            let uuid = fields
                .remove("uuid")
                .unwrap_or_else(|| super::refs::new_uuid().into());
            let mut event = json!({"op": "save", "uuid": uuid});
            if let Some(repo) = fields.remove("repo") {
                event["repo"] = repo;
            }
            vec![event]
        }
        // 只读：不发事件，回执里带视口。
        "viewport" => Vec::new(),
        "send" => {
            let raw = match raw.as_deref() {
                None | Some("-") => stdin()?,
                Some(raw) => raw.to_string(),
            };
            let value = serde_json::from_str::<Value>(&raw)
                .map_err(|error| format!("send: invalid JSON: {error}"))?;
            match value {
                Value::Array(items) => items,
                value => vec![value],
            }
        }
        other => return Err(format!("unknown panel action `{other}`\n{USAGE}")),
    };
    // 本地先校验，错误直接告诉调用方。
    parse_events(&Value::Array(events.clone())).map_err(|error| error.0)?;
    let panel = match (id, action.as_str()) {
        (Some(id), _) => id,
        (None, "send") => events
            .iter()
            .find_map(|event| event.get("panel").and_then(Value::as_str))
            .map(str::to_string)
            .ok_or_else(|| format!("send: give --id or a `panel` field\n{USAGE}"))?,
        (None, _) => require_id(None)?,
    };
    Ok(PanelCommand { panel, events })
}

/// 退出码：gsdv 拒绝了事件（未知面板 / 块、字段类型不对……）。
pub const EXIT_REJECTED: i32 = 1;
/// 退出码：命令用法错误或事件没通过本地校验。
pub const EXIT_USAGE: i32 = 2;

/// 把回执变成输出与退出码：视口写 stdout，错误写 stderr。`events` 用于在多事件时标出是哪一个。
///
/// 适用场景：`gsdv panel` 收到回执后。示例：全部成功、视口 640x480 ->
/// stdout `panel plan viewport: 640x480 px`，返回 0。
pub fn report_outcome(
    outcome: &client::AckOutcome,
    panel: &str,
    events: &[Value],
    stdout: &mut impl std::io::Write,
    stderr: &mut impl std::io::Write,
) -> i32 {
    match outcome {
        client::AckOutcome::Unsupported => 0,
        client::AckOutcome::TimedOut => {
            let _ = writeln!(
                stderr,
                "gsdv panel: no acknowledgement from gsdv within {} s (it may be busy); \
                 the update was sent but not confirmed",
                client::RESULT_ACK_TIMEOUT.as_secs()
            );
            0
        }
        client::AckOutcome::Acked { acks, viewport } => {
            if let Some(viewport) = viewport {
                let _ = writeln!(
                    stdout,
                    "panel {panel} viewport: {}x{} px",
                    viewport.width, viewport.height
                );
            }
            let mut code = 0;
            for (index, ack) in acks.iter().enumerate() {
                let Some(error) = &ack.error else {
                    continue;
                };
                code = EXIT_REJECTED;
                let at = if events.len() > 1 {
                    let op = events
                        .get(index)
                        .and_then(|event| event.get("op"))
                        .and_then(Value::as_str)
                        .unwrap_or("?");
                    format!("event {index} ({op}): ")
                } else {
                    String::new()
                };
                let _ = writeln!(stderr, "gsdv panel: error: {at}{error}");
                if let Some(hint) = &ack.hint {
                    let _ = writeln!(stderr, "  hint: {hint}");
                }
            }
            code
        }
    }
}

/// `gsdv panel` 入口：返回进程退出码。不在 gsdv 里时静默成功。
///
/// 0：已应用，或不在 gsdv 里 / 连不上 / 旧版 gsdv 不回执 / 回执超时（都不让命令失败）；
/// 1：gsdv 拒绝了至少一个事件（stderr 给出错误与提示）；2：用法错误。
pub fn run_panel<I>(args: I) -> i32
where
    I: IntoIterator<Item = String>,
{
    let args: Vec<String> = args.into_iter().collect();
    if matches!(
        args.first().map(String::as_str),
        Some("-h" | "--help" | "help")
    ) {
        println!("{USAGE}");
        return 0;
    }
    let command = match parse_panel_args(args, read_send_stdin) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("gsdv panel: {message}");
            return EXIT_USAGE;
        }
    };
    // The reference a save prints once it is there.
    let saved = command
        .events
        .iter()
        .find(|event| event["op"] == "save")
        .and_then(|event| event["uuid"].as_str());
    let Some(endpoint) = client::env_endpoint() else {
        if saved.is_some() {
            eprintln!("gsdv panel: save works only inside gsdv; nothing was saved");
            return EXIT_REJECTED;
        }
        return 0;
    };
    let sent = client::send_oneshot(&endpoint, &command.panel, &command.events);
    if let Some(uuid) = saved {
        return match &sent {
            Ok(client::AckOutcome::Acked { acks, .. }) if acks.iter().all(|ack| ack.is_ok()) => {
                println!("{}{uuid}", super::refs::MARK);
                0
            }
            Ok(outcome @ client::AckOutcome::Acked { .. }) => report_outcome(
                outcome,
                &command.panel,
                &command.events,
                &mut std::io::sink(),
                &mut std::io::stderr(),
            ),
            Ok(_) => {
                eprintln!("gsdv panel: save was not confirmed; do not refer to it yet");
                EXIT_REJECTED
            }
            Err(error) => {
                eprintln!("gsdv panel: nothing was saved: {error:#}");
                EXIT_REJECTED
            }
        };
    }
    match sent {
        Ok(outcome) => report_outcome(
            &outcome,
            &command.panel,
            &command.events,
            &mut std::io::stdout(),
            &mut std::io::stderr(),
        ),
        Err(error) if error.to_string().contains("too large") => {
            eprintln!("gsdv panel: {error:#}");
            EXIT_USAGE
        }
        Err(error) => {
            eprintln!("gsdv panel: gsdv is not reachable ({error:#}); update skipped");
            0
        }
    }
}

/// `send` 等待 stdin 新数据的最长空闲时间：管道一直不关时报错退出，而不是永远挂着。
const STDIN_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// 读 `panel send` 的 stdin。stdin 是终端时直接报错（agent 的 PTY 里没人输入，会永远等）。
fn read_send_stdin() -> Result<String, String> {
    if std::io::stdin().is_terminal() {
        return Err(
            "send: stdin is a terminal; pass the JSON as an argument, or pipe it \
             (`gsdv panel send --id ID - <<'JSON'`)"
                .to_string(),
        );
    }
    read_with_idle_timeout(std::io::stdin(), STDIN_IDLE_TIMEOUT)
}

/// 在后台线程里读到 EOF；连续 `idle` 没有新数据就放弃（读线程随进程退出）。
fn read_with_idle_timeout<R: Read + Send + 'static>(
    mut reader: R,
    idle: Duration,
) -> Result<String, String> {
    let (tx, rx) = mpsc::channel::<std::io::Result<Vec<u8>>>();
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => return,
                Ok(n) => {
                    if tx.send(Ok(buffer[..n].to_vec())).is_err() {
                        return;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => {
                    let _ = tx.send(Err(error));
                    return;
                }
            }
        }
    });
    let mut bytes = Vec::new();
    loop {
        match rx.recv_timeout(idle) {
            Ok(Ok(chunk)) => bytes.extend_from_slice(&chunk),
            Ok(Err(error)) => return Err(format!("send: reading stdin failed: {error}")),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "send: no end of input on stdin after {} s; pass the JSON as an argument \
                     or close stdin",
                    idle.as_secs_f32()
                ));
            }
        }
    }
    String::from_utf8(bytes).map_err(|_| "send: stdin is not valid UTF-8".to_string())
}

#[cfg(test)]
#[path = "cli_test.rs"]
mod tests;
