//! `gsdv panel open|set|append|status|close|send`：单次面板操作，不需要常驻进程。

use super::client;
use super::protocol::{PanelLayout, parse_events};
use serde_json::{Map, Value, json};
use std::path::Path;

const USAGE: &str = "usage:
  gsdv panel open   --id ID [--title T] [--layout right|bottom|modal|auto] [--md TEXT | --md-file FILE]
  gsdv panel set    --id ID --block B [--md TEXT] [--md-file FILE] [--value V] [--label L] [--tone good|bad|neutral] [--json OBJ] [--replace]
  gsdv panel append --id ID --block B [--rows JSON] [--line TEXT]... [--text TEXT]
  gsdv panel status --id ID --state running|ok|failed [--text T]
  gsdv panel close  --id ID
  gsdv panel send   [--id ID] JSON|-        (raw event object or array; `-` reads stdin)";

/// 解析出的单次操作：默认面板 id + 事件。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PanelCommand {
    pub panel: String,
    pub events: Vec<Value>,
}

/// 解析 `gsdv panel …` 参数（不含 `panel`）。
pub(crate) fn parse_panel_args<I>(
    args: I,
    stdin: impl FnOnce() -> String,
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
        "send" => {
            let raw = match raw.as_deref() {
                None | Some("-") => stdin(),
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

/// `gsdv panel` 入口：返回进程退出码。不在 gsdv 里时静默成功。
pub(crate) fn run_panel<I>(args: I) -> i32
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
    let command = match parse_panel_args(args, || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
        text
    }) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("gsdv panel: {message}");
            return 2;
        }
    };
    let Some(endpoint) = client::env_endpoint() else {
        return 0;
    };
    match client::send_oneshot(&endpoint, &command.panel, &command.events) {
        Ok(()) => 0,
        Err(error) if error.to_string().contains("too large") => {
            eprintln!("gsdv panel: {error:#}");
            2
        }
        Err(error) => {
            eprintln!("gsdv panel: gsdv is not reachable ({error:#}); update skipped");
            0
        }
    }
}

#[cfg(test)]
#[path = "cli_test.rs"]
mod tests;
