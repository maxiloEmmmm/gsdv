//! K 忙闲：从 events.jsonl 的 `busy` / `idle` / `start` / `stop` 行还原每个 K 的忙碌区间。
use crate::nmk_journal::NmkEvent;
use crate::nmk_model::NmkRole;
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// 只读 journal 尾部这么多字节（大文件不整读）。例：1 MiB。
const TAIL_BYTES: u64 = 1024 * 1024;

/// 一个 K 的一段忙碌。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// K 的 ID，例：`k2`。
    pub agent: String,
    /// 开始（Unix 毫秒）。
    pub start: u64,
    /// 结束（Unix 毫秒）；还在忙为 `None`。
    pub end: Option<u64>,
}

/// 读工作区 journal 的尾部并还原忙碌区间。阻塞 IO，只在后台调用。
///
/// 例：没有 journal 文件 -> `[]`。
pub fn read_tail(workspace: &Path) -> Vec<Activity> {
    let Some(dir) = crate::nmk_worktree::workspace_dir(workspace) else {
        return Vec::new();
    };
    let Ok(mut file) = std::fs::File::open(dir.join("events.jsonl")) else {
        return Vec::new();
    };
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = len.saturating_sub(TAIL_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    // 从中间开始读时第一行不完整：丢掉。
    let text = if start > 0 {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    parse(text)
}

/// 把 journal 行还原成 K 的忙碌区间：`busy` 开一段，`idle` / `stop` / 下一次 `start` 结束它。
///
/// 例：`busy k1 @1000`、`idle k1 @4000`、`busy k2 @5000` ->
/// `[k1 1000..4000, k2 5000..]`。
pub fn parse(text: &str) -> Vec<Activity> {
    let mut out: Vec<Activity> = Vec::new();
    for line in text.lines() {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let (Some(ev), Some(agent), Some(at)) = (
            row.get("ev").and_then(Value::as_str),
            row.get("agent").and_then(Value::as_str),
            row.get("at").and_then(Value::as_u64),
        ) else {
            continue;
        };
        if NmkRole::of(agent) != Some(NmkRole::K) {
            continue;
        }
        let open = out
            .iter_mut()
            .rev()
            .find(|item| item.agent == agent && item.end.is_none());
        if ev == NmkEvent::Busy.as_str() {
            if open.is_none() {
                out.push(Activity {
                    agent: agent.to_owned(),
                    start: at,
                    end: None,
                });
            }
        } else if [NmkEvent::Idle, NmkEvent::Stop, NmkEvent::Start]
            .iter()
            .any(|event| event.as_str() == ev)
            && let Some(open) = open
        {
            open.end = Some(at.max(open.start));
        }
    }
    out
}
