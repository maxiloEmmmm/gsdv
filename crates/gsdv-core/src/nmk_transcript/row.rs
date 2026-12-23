//! One JSONL row of a CLI's record file as plain text: what was said and received, commands and
//! the shortened output. Reasoning, encrypted payloads, what the CLI injects and its bookkeeping
//! give nothing.
use serde_json::Value;

/// Longest message, command and output shown, in characters; the middle goes first.
const MESSAGE: usize = 2000;
const COMMAND: usize = 1500;
const OUTPUT: usize = 600;

/// The entries of one row, of either CLI, in order. Example: Codex {"type":"response_item",
/// "payload":{"type":"message","role":"user","content":[{"text":"改按钮"}]}} -> ["[12-23
/// 01:10:02] 收到：改按钮"]; a token count, a cut row -> [].
pub(super) fn entries(line: &[u8]) -> Vec<String> {
    let Ok(row) = serde_json::from_slice::<Value>(line) else {
        return Vec::new();
    };
    let parts = match row["type"].as_str() {
        Some("response_item") => codex(&row["payload"]).into_iter().collect(),
        Some(role @ ("user" | "assistant")) if row["isMeta"] != true => {
            claude(role == "assistant", &row["message"]["content"])
        }
        _ => Vec::new(),
    };
    let at = time(row["timestamp"].as_str().unwrap_or_default());
    parts
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(what, text)| format!("[{at}] {what}：{text}"))
        .collect()
}

/// A row's time in the local zone. Example: "2026-12-22T17:10:02.123Z" -> "12-23 01:10:02";
/// anything else -> "?".
fn time(stamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(stamp).map_or_else(
        |_| "?".to_owned(),
        |at| {
            at.with_timezone(&chrono::Local)
                .format("%m-%d %H:%M:%S")
                .to_string()
        },
    )
}

/// One item of a Codex rollout as (what it is, text). Example: a `custom_tool_call` with input
/// "make t" -> ("命令", "make t"); a developer message -> None.
fn codex(item: &Value) -> Option<(&'static str, String)> {
    let said = |content: &Value| message(&texts(content));
    match item["type"].as_str()? {
        "message" => match item["role"].as_str()? {
            "assistant" => Some(("说", said(&item["content"]))),
            "user" => Some(("收到", said(&item["content"]))),
            _ => None,
        },
        "agent_message" => Some(("收到", said(&item["content"]))),
        "custom_tool_call" => Some(("命令", cut(item["input"].as_str()?, COMMAND))),
        "local_shell_call" => Some(("命令", cut(&words(&item["action"]["command"]), COMMAND))),
        // Waiting for a running command: what it printed comes as the output.
        "function_call" if item["name"] == "wait" => None,
        "function_call" => {
            let arguments = serde_json::from_str(item["arguments"].as_str()?).ok()?;
            let name = item["name"].as_str()?;
            Some(("命令", cut(&call(name, &arguments), COMMAND)))
        }
        "custom_tool_call_output" | "function_call_output" => {
            Some(("输出", cut(&printed(&item["output"]), OUTPUT)))
        }
        _ => None,
    }
}

/// The blocks of a Claude message as (what each is, text). Example: [{"type":"tool_use","name":
/// "Bash","input":{"command":"make t"}}] -> [("命令", "make t")]; a thinking block -> [].
fn claude(assistant: bool, content: &Value) -> Vec<(&'static str, String)> {
    let said = |text: &str| (if assistant { "说" } else { "收到" }, message(text));
    let Some(blocks) = content.as_array() else {
        return content.as_str().map(said).into_iter().collect();
    };
    blocks
        .iter()
        .filter_map(|block| match block["type"].as_str()? {
            "text" => Some(said(block["text"].as_str()?)),
            "tool_use" => {
                let name = block["name"].as_str().unwrap_or_default();
                Some(("命令", cut(&call(name, &block["input"]), COMMAND)))
            }
            "tool_result" => Some(("输出", cut(&texts(&block["content"]), OUTPUT))),
            _ => None,
        })
        .collect()
}

/// A tool call as one line: the shell command itself, else the tool and its arguments without
/// encrypted ones. Example: ("Bash", {"command": "make t"}) -> "make t"; ("spawn_agent",
/// {"task_name": "k01", "message": "gAAAAAB…"}) -> "spawn_agent {\"task_name\":\"k01\"}".
fn call(name: &str, arguments: &Value) -> String {
    for key in ["command", "cmd"] {
        let command = words(&arguments[key]);
        if !command.is_empty() {
            return command;
        }
    }
    let mut shown = arguments.clone();
    if let Value::Object(map) = &mut shown {
        map.retain(|_, value| !value.as_str().is_some_and(|text| text.starts_with("gAAAA")));
    }
    format!("{name} {shown}")
}

/// A command given as text or as its words. Example: ["make", "t"] -> "make t"; "make t" -> the
/// same; anything else -> "".
fn words(command: &Value) -> String {
    match command {
        Value::String(text) => text.clone(),
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            words.join(" ")
        }
        _ => String::new(),
    }
}

/// The text of a message's content: itself, or its text blocks one per line. Example:
/// [{"type":"input_text","text":"a"},{"encrypted_content":"…"}] -> "a".
fn texts(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .collect();
            texts.join("\n")
        }
        _ => String::new(),
    }
}

/// What a Codex command printed: Codex wraps it in a header and JSON rows. Example: ["Script
/// completed\nWall time 0.4 seconds\nOutput:\n", "{\"exit_code\":1,\"output\":\"no\\n\"}"] ->
/// "no\n（退出码 1）"; a plain text -> itself.
fn printed(output: &Value) -> String {
    let parts: Vec<&str> = match output {
        Value::String(text) => vec![text],
        Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
        _ => Vec::new(),
    };
    let mut shown = Vec::new();
    for part in parts {
        let part = match part.split_once("\nOutput:\n") {
            Some((head, rest))
                if head.starts_with("Script completed") || head.starts_with("Script running") =>
            {
                rest
            }
            _ => part,
        };
        match serde_json::from_str::<Value>(part) {
            Ok(value) if value.is_object() || value.is_array() => {
                let found = shown.len();
                outputs(&value, &mut shown);
                if shown.len() == found {
                    shown.push(part.to_owned());
                }
            }
            _ => shown.push(part.to_owned()),
        }
    }
    shown.retain(|text| !text.trim().is_empty());
    shown.join("\n")
}

/// Collect every `output` text inside a JSON result, with a non-zero exit code. Example:
/// {"value":{"exit_code":0,"output":"ok"}} -> ["ok"].
fn outputs(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            let Some(text) = map.get("output").and_then(Value::as_str) else {
                map.values().for_each(|value| outputs(value, into));
                return;
            };
            let code = map.get("exit_code").and_then(Value::as_i64).unwrap_or(0);
            into.push(match code {
                0 => text.trim_end().to_owned(),
                code => format!("{}\n（退出码 {code}）", text.trim_end()),
            });
        }
        Value::Array(values) => values.iter().for_each(|value| outputs(value, into)),
        _ => {}
    }
}

/// A message as shown; "" for one the CLI wrote itself (the AGENTS.md it puts first, and what is
/// wrapped in one tag) and for one between Codex agents whose payload is encrypted. Example: "改按钮" -> the same; "<environment_context>…</environment_context>"
/// -> "".
fn message(text: &str) -> String {
    let text = text.trim();
    let tag = text
        .strip_prefix('<')
        .and_then(|rest| rest.split(['>', ' ']).next());
    let wrapped = tag.is_some_and(|tag| !tag.is_empty() && text.ends_with(&format!("</{tag}>")));
    let encrypted = text.starts_with("Message Type:") && text.ends_with("Payload:");
    if wrapped || encrypted || text.starts_with("# AGENTS.md instructions") {
        return String::new();
    }
    cut(text, MESSAGE)
}

/// At most `limit` characters of `text`: its start and end around what was left out. Example:
/// (2500 characters, 2000) -> the first 1000 "…[省略 500 字]…" the last 1000.
fn cut(text: &str, limit: usize) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let position = |nth: usize| {
        text.char_indices()
            .nth(nth)
            .map_or(text.len(), |(at, _)| at)
    };
    let (head, tail) = (position(limit / 2), position(count - limit / 2));
    let left_out = count - 2 * (limit / 2);
    format!("{} …[省略 {left_out} 字]… {}", &text[..head], &text[tail..])
}
