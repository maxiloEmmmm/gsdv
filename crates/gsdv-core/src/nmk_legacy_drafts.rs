//! Upgrade of ledgers written while N actions waited for the user's `done` (drafts): they are
//! not run now. Each N that had drafts gets one note listing them, in its own words where it
//! wrote them (`for_user`), so it can redo what still matters; then the drafts are gone.
use crate::nmk_model::NmkState;
use serde_json::Value;

/// Characters of quoted text kept per line, e.g. 60.
const QUOTE_CHARS: usize = 60;

/// Drop every N's old drafts, leaving each N one upgrade note in its news; returns (N, how
/// many) per N. Example: n-a with an answer to d3 and a spec edit -> [("n-a", 2)] and n-a's
/// news gets 「升级说明：以下动作当时没有发出…\n- 回答 d3：…\n- 改规格 …」.
pub fn drop_into_news(state: &mut NmkState) -> Vec<(String, usize)> {
    let drafts = std::mem::take(&mut state.legacy_drafts);
    let mut dropped = Vec::new();
    for (n, rows) in drafts {
        if rows.is_empty() {
            continue;
        }
        let lines: Vec<String> = rows.iter().map(|row| format!("- {}", line(row))).collect();
        let note = format!(
            "升级说明：gsdv 不再有待发出和 done，你的命令现在立即生效。以下动作当时没有发出，已经丢弃；仍需要的就重新做（文档改动带上 --why）：\n{}",
            lines.join("\n")
        );
        state.news.entry(n.clone()).or_default().push(note);
        dropped.push((n, rows.len()));
    }
    dropped
}

/// One old draft in plain words: the N's `for_user` text when it wrote one, else what the
/// action was. Example: {"action":{"Answer":{"decision":"d3","text":"30 秒"}}} -> "回答 d3：30 秒";
/// with "for_user":"同意超时 30 秒" -> "同意超时 30 秒".
fn line(row: &Value) -> String {
    if let Some(text) = row["for_user"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    {
        return clip(text);
    }
    let Some((kind, body)) = row["action"].as_object().and_then(|map| map.iter().next()) else {
        return "（无法识别的旧动作）".to_owned();
    };
    let get = |key: &str| body[key].as_str().unwrap_or_default();
    match kind.as_str() {
        "Review" if body["feedback"].is_string() => {
            format!("退回 {}：{}", get("change"), clip(get("feedback")))
        }
        "Review" => format!("验收 {}", get("change")),
        "Amend" => format!("修订 {}：{}", get("change"), clip(get("text"))),
        "Answer" => format!("回答 {}：{}", get("decision"), clip(get("text"))),
        "Spec" => format!("改规格 {}", get("target")),
        "Request" => format!("请求 {} 修改：{}", get("node"), clip(get("text"))),
        "Notify" => format!("通知下层：{}", clip(get("text"))),
        "Handoff" => format!("交接 {}：{}", get("node"), clip(get("text"))),
        "HandoffWithdraw" => format!("撤回给 {} 的交接", get("node")),
        "Withdraw" => format!("撤回 {}：{}", get("decision"), clip(get("reason"))),
        "StartSteps" => "启动全部 step".to_owned(),
        "Submit" => format!("提交 {}：{}", get("kind"), clip(get("text"))),
        "Discard" => format!("放弃 {}", get("target")),
        "Depend" => format!("让 {} 等别的事项", get("decision")),
        "Cancel" => format!("取消 {}：{}", get("change"), clip(get("reason"))),
        other => other.to_owned(),
    }
}

/// The first line of `text`, at most [`QUOTE_CHARS`] characters, e.g. "a\nb" -> "a".
fn clip(text: &str) -> String {
    let first = text.trim().lines().next().unwrap_or_default();
    let mut out: String = first.chars().take(QUOTE_CHARS).collect();
    if first.chars().count() > QUOTE_CHARS {
        out.push('…');
    }
    out
}
