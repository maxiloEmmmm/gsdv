//! What one draft's command did, as one line for the `done` receipt (the journal `done` row's
//! `items` and the `[NMK done]` mail carry the same line): one formatter per command kind,
//! read from the command's reply. Kinds whose headline already says everything have none.
use crate::nmk_canvas::{PartStarts, StepStarts};
use serde_json::Value;

/// A submit's change, and where it waits for an intent when it has none. Example:
/// {"change_id": "c22", …} -> Some("c22"); {"change_id": "c8", "held": {"anchor":
/// "shop-web#p003", …}} -> Some("c8（等意图：shop-web#p003）").
pub(super) fn submit(reply: &Value) -> Option<String> {
    let change = reply["change_id"].as_str()?;
    Some(match reply["held"]["anchor"].as_str() {
        Some(anchor) => format!("{change}（等意图：{anchor}）"),
        None => change.to_owned(),
    })
}

/// A request's decision of the asked N; the same request sent before names that one.
/// Example: {"decision_id": "d40"} -> Some("d40"); with "duplicate": true -> "d40（已有同样的请求）".
pub(super) fn request(reply: &Value) -> Option<String> {
    let id = reply["decision_id"].as_str()?;
    Some(if reply["duplicate"].as_bool() == Some(true) {
        format!("{id}（已有同样的请求）")
    } else {
        id.to_owned()
    })
}

/// A spec write's commit, short. Example: {"commit": "3f2a1b0c9d8e…"} -> Some("3f2a1b0c").
pub(super) fn spec(reply: &Value) -> Option<String> {
    reply["commit"]
        .as_str()
        .map(|commit| commit[..commit.len().min(8)].to_owned())
}

/// What `start-steps` did with each step, named by `name` (its title); a step already at work
/// shows its open change from `open` when it has one, else it holds an unused permission.
/// Example: queued [a, b], active [c (c19), e], failed {d: "x"} -> "启动 5 个 step：已排队 a、b；
/// 已有变更 c（c19）；已授权待提交 e；失败 d：x"; with `--parts` -> "…；各部分 2 个 step：已排队 f、g".
pub(super) fn start_steps(
    starts: &StepStarts,
    name: impl Fn(&str) -> String,
    open: impl Fn(&str) -> Option<String>,
) -> String {
    let count = starts.queued.len() + starts.active.len() + starts.failed.len();
    let mut line = format!(
        "启动 {count} 个 step：{}",
        groups(&starts.queued, &starts.active, &starts.failed, &name, &open)
    );
    if let Some(parts) = &starts.parts {
        line.push_str(&format!("；{}", part_starts(parts, &name, &open)));
    }
    line
}

/// The `--parts` half of [`start_steps`]. Example: queued [f], skipped ["gamma#pg01"] ->
/// "各部分 1 个 step：已排队 f；跳过 gamma#pg01".
fn part_starts(
    parts: &PartStarts,
    name: &impl Fn(&str) -> String,
    open: &impl Fn(&str) -> Option<String>,
) -> String {
    let count = parts.queued.len() + parts.active.len() + parts.failed.len();
    let mut line = format!(
        "各部分 {count} 个 step：{}",
        groups(&parts.queued, &parts.active, &parts.failed, name, open)
    );
    if !parts.skipped.is_empty() {
        line.push_str(&format!("；跳过 {}", parts.skipped.join("、")));
    }
    line
}

/// The non-empty groups of one start, joined by "；".
/// Example: ([a], [c], {}) with c19 open on c -> "已排队 a；已有变更 c（c19）"; all empty -> "无".
fn groups(
    queued: &[String],
    active: &[String],
    failed: &std::collections::BTreeMap<String, String>,
    name: &impl Fn(&str) -> String,
    open: &impl Fn(&str) -> Option<String>,
) -> String {
    let names = |ids: &[&String]| ids.iter().map(|id| name(id)).collect::<Vec<_>>().join("、");
    let queued: Vec<&String> = queued.iter().collect();
    let (changed, granted): (Vec<&String>, Vec<&String>) =
        active.iter().partition(|id| open(id).is_some());
    let mut groups = Vec::new();
    if !queued.is_empty() {
        groups.push(format!("已排队 {}", names(&queued)));
    }
    if !changed.is_empty() {
        let list: Vec<String> = changed
            .iter()
            .map(|id| format!("{}（{}）", name(id), open(id).unwrap_or_default()))
            .collect();
        groups.push(format!("已有变更 {}", list.join("、")));
    }
    if !granted.is_empty() {
        groups.push(format!("已授权待提交 {}", names(&granted)));
    }
    if !failed.is_empty() {
        let list: Vec<String> = failed
            .iter()
            .map(|(id, error)| format!("{}：{error}", name(id)))
            .collect();
        groups.push(format!("失败 {}", list.join("、")));
    }
    if groups.is_empty() {
        "无".to_owned()
    } else {
        groups.join("；")
    }
}
