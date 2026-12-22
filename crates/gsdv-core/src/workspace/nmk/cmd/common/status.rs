//! `status [--ns NS | --all]`: per NS its main dialogue, pending questions, N (process, bound
//! M) and M rows (process, K, unread, open changes with states, §11 marks).
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_ledger::{AgentRole, QKind, QState, main_agent_id};
use serde_json::{Value, json};

/// Run `status`. Example: c-main, no flags -> "工作区 /w\nNS Main（main）· 主对话 c-main 在跑 · …".
pub(super) fn run(view: &View, ns: Option<&str>, all: bool) -> Handled {
    let shown: Vec<String> = if all {
        view.ledger.ns.keys().cloned().collect()
    } else {
        vec![view.ns(ns).map_err(refuse)?]
    };
    let mut text = format!("工作区 {}", view.workspace.display());
    if let Some(reason) = &view.paused {
        text.push_str(&format!("\n⚠ NMK 已暂停：存储写入失败（{reason}），只能读"));
    }
    if let Some(pause) = &view.ledger.environment_pause {
        text.push_str(&format!(
            "\n⚠ 工作区暂停：{}（{} 报告，{}）",
            pause.reason,
            pause.reported_by,
            fmt::ago(view.now, pause.at)
        ));
    }
    if !view.ledger.land_queue.is_empty() {
        let queue: Vec<&str> = view.ledger.land_queue.iter().map(String::as_str).collect();
        text.push_str(&format!("\n合入队列：{}", queue.join(" → ")));
    }
    let mut out = Vec::new();
    for id in &shown {
        let (block, value) = ns_block(view, id);
        text.push_str(&format!("\n{block}"));
        out.push(value);
    }
    if !all && view.ledger.ns.len() > 1 {
        text.push_str(&format!("\n其他 NS：`status --all`（{}）", view.ns_list()));
    }
    Ok(Out {
        text,
        json: json!({
            "workspace": view.workspace,
            "paused": view.paused,
            "environment_pause": view.ledger.environment_pause,
            "land_queue": view.ledger.land_queue,
            "ns": out,
        }),
    })
}

/// One NS as text and JSON. Example: main -> ("NS Main（main）· 主对话 c-main 在跑 · 待确认 1
/// （焦点 d3）· 在途 2\n  N n1「ui」在跑 → m1\n  M m1 …", {...}).
fn ns_block(view: &View, ns: &str) -> (String, Value) {
    let ledger = view.ledger;
    let main = main_agent_id(ns);
    let main_live = view.live_of(&main);
    let pending: Vec<&str> = ledger
        .questions
        .iter()
        .filter(|(_, question)| question.ns == ns && question.state == QState::Pending)
        .map(|(id, _)| id.as_str())
        .collect();
    let focus = ledger.ns.get(ns).and_then(|ns| ns.focus.clone());
    let rows = view.m_rows(Some(ns));
    let open: usize = rows.iter().map(|row| row.flights.len()).sum();
    let mut text = format!(
        "NS {}（{ns}）· 主对话 {main} {} · 待确认 {}",
        view.ns_label(ns),
        if main_live.running {
            "在跑"
        } else {
            "休眠"
        },
        pending.len()
    );
    if let Some(focus) = &focus {
        text.push_str(&format!("（焦点 {focus}）"));
    }
    text.push_str(&format!(" · 在途 {open}"));
    if let Some(mark) = fmt::unconnected(main_live, &main) {
        text.push_str(&format!("\n  {mark}"));
    }
    // Changed documents no M owns: nothing moves on them until the user names the M.
    for (id, question) in ledger
        .questions
        .iter()
        .filter(|(_, question)| question.ns == ns && question.state == QState::Pending)
    {
        if let QKind::Route { node, editor } = &question.kind {
            text.push_str(&format!(
                "\n  ⚠ 待指定 M：{node}（{editor} 改的）没有 M → 待确认 {id}"
            ));
        }
    }
    let mut ns_rows = Vec::new();
    for (id, agent) in ledger
        .agents
        .iter()
        .filter(|(_, agent)| agent.ns == ns && agent.role == AgentRole::N)
    {
        let live = view.live_of(id);
        let bound = ledger.bound_ms(id);
        text.push_str(&format!(
            "\n  N {id}「{}」{} → {}",
            agent.label,
            if live.running { "在跑" } else { "休眠" },
            if bound.is_empty() {
                "未绑定 M".to_owned()
            } else {
                bound.join(", ")
            }
        ));
        if let Some(mark) = fmt::unconnected(live, id) {
            text.push_str(&format!("\n    {mark}"));
        }
        ns_rows.push(json!({"id": id, "label": agent.label, "live": live, "bound": bound}));
    }
    if rows.is_empty() {
        text.push_str("\n  （还没有 M）");
    }
    for row in &rows {
        text.push_str(&format!("\n{}", fmt::m_row(view, row, "  ")));
    }
    let value = json!({
        "id": ns,
        "label": view.ns_label(ns),
        "main": {"id": main, "live": main_live},
        "pending": pending,
        "focus": focus,
        "open": open,
        "n": ns_rows,
        "m": rows,
    });
    (text, value)
}
