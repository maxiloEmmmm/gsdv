//! 单次命令的确认回执（docs/live-panel-design.md §5.1）。
//!
//! `gsdv panel` 在 hello 里带 `"ack": true`；gsdv 收到 hello 立即回一行 `{"ack":"hello"}`，
//! 连接结束（bye / EOF）后由 app 在应用完事件时通过 [`AckSender`] 交回结果，连接任务再写回
//! 每个事件一行 `{"ok":true}` / `{"ok":false,"error":…,"hint":…}`，最后一行 `{"done":true}`。

use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

/// 一个事件的应用结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventAck {
    pub error: Option<String>,
    pub hint: Option<String>,
}

impl EventAck {
    pub(crate) fn ok() -> Self {
        Self {
            error: None,
            hint: None,
        }
    }

    pub(crate) fn rejected(error: impl Into<String>, hint: Option<String>) -> Self {
        Self {
            error: Some(error.into()),
            hint,
        }
    }

    pub(crate) fn is_ok(&self) -> bool {
        self.error.is_none()
    }

    pub(crate) fn to_value(&self, index: usize) -> Value {
        match &self.error {
            None => json!({"i": index, "ok": true}),
            Some(error) => {
                let mut value = json!({"i": index, "ok": false, "error": error});
                if let Some(hint) = &self.hint {
                    value["hint"] = Value::String(hint.clone());
                }
                value
            }
        }
    }

    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let ok = value.get("ok")?.as_bool()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        Some(if ok {
            Self::ok()
        } else {
            Self::rejected(
                text("error").unwrap_or_else(|| "rejected".into()),
                text("hint"),
            )
        })
    }
}

/// hello 回执行（连接任务直接写，不经过 UI 线程）：客户端据此区分“新版 gsdv”和“旧版不回执”。
pub(crate) const HELLO_ACK_LINE: &str = r#"{"ack":"hello","v":1}"#;
/// 结果结束行。
pub(crate) const DONE_LINE: &str = r#"{"done":true}"#;

/// 编码回执：每个事件一行，最后 `done`。
pub(crate) fn encode_acks(acks: &[EventAck]) -> String {
    let mut out = String::new();
    for (index, ack) in acks.iter().enumerate() {
        out.push_str(&ack.to_value(index).to_string());
        out.push('\n');
    }
    out.push_str(DONE_LINE);
    out.push('\n');
    out
}

/// 回执通道（app 侧在 drain 里调用 [`AckSender::send`]，非阻塞）。
///
/// 包一层 `Arc<Mutex<Option<_>>>`，让携带它的 `PanelAppEvent` 仍可 `Clone` / `Debug`；
/// 只有第一次 `send` 生效。
#[derive(Clone)]
pub(crate) struct AckSender(Arc<Mutex<Option<oneshot::Sender<Vec<EventAck>>>>>);

impl std::fmt::Debug for AckSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AckSender")
    }
}

impl AckSender {
    pub(crate) fn channel() -> (Self, oneshot::Receiver<Vec<EventAck>>) {
        let (tx, rx) = oneshot::channel();
        (Self(Arc::new(Mutex::new(Some(tx)))), rx)
    }

    pub(crate) fn send(&self, acks: Vec<EventAck>) {
        let sender = self.0.lock().ok().and_then(|mut slot| slot.take());
        if let Some(sender) = sender {
            let _ = sender.send(acks);
        }
    }
}

/// 最接近的候选（编辑距离 ≤ max(1, len/3)；大小写不敏感完全相等优先）。
pub(crate) fn closest<'a>(target: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let lower = target.to_lowercase();
    if let Some(exact) = candidates
        .iter()
        .find(|candidate| candidate.to_lowercase() == lower)
    {
        return Some(exact);
    }
    let limit = (target.chars().count() / 3).max(1);
    candidates
        .iter()
        .map(|candidate| (edit_distance(&lower, &candidate.to_lowercase()), *candidate))
        .filter(|(distance, _)| *distance <= limit)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// 编辑距离（相邻换位算一次：`plna` → `plan` 为 1）。
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let width = b.len() + 1;
    let mut d = vec![0_usize; (a.len() + 1) * width];
    for i in 0..=a.len() {
        d[i * width] = i;
    }
    for (j, cell) in d.iter_mut().enumerate().take(width) {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[(i - 1) * width + j] + 1)
                .min(d[i * width + j - 1] + 1)
                .min(d[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[(i - 2) * width + j - 2] + 1);
            }
            d[i * width + j] = best;
        }
    }
    d[a.len() * width + b.len()]
}

/// `` `a`, `b` ``；最多列 12 个。
fn list_ids(ids: &[&str]) -> String {
    let mut text = ids
        .iter()
        .take(12)
        .map(|id| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(", ");
    if ids.len() > 12 {
        text.push_str(&format!(", … ({} total)", ids.len()));
    }
    text
}

/// 面板不存在时的提示。
pub(crate) fn unknown_panel_hint(target: &str, existing: &[&str]) -> String {
    let create = format!("use `gsdv panel open --id {target}` (or a `layout` event) to create it");
    if existing.is_empty() {
        return format!("no panels are open in this workspace; {create}");
    }
    let guess = closest(target, existing)
        .map(|id| format!("did you mean `{id}`? "))
        .unwrap_or_default();
    format!("{guess}open panels: {}; {create}", list_ids(existing))
}

/// 块不存在时的提示。
pub(crate) fn unknown_block_hint(panel: &str, target: &str, existing: &[&str]) -> String {
    if existing.is_empty() {
        return format!(
            "panel `{panel}` has no blocks with an id; add one with `layout` or `insert`"
        );
    }
    let guess = closest(target, existing)
        .map(|id| format!("did you mean `{id}`? "))
        .unwrap_or_default();
    format!("{guess}blocks in panel `{panel}`: {}", list_ids(existing))
}

#[cfg(test)]
#[path = "ack_test.rs"]
mod tests;
