//! `overview [--markdown]`: the whole workspace as one Markdown page — per NS its main
//! dialogue, N, the M table with marks, open changes, pending questions — and the unfinished
//! document tree with owners. `--panel` (a Live Panel) is not in this build.
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_ledger::{AgentRole, QState, main_agent_id};
use crate::nmk_tree::{rows, visible};
use serde_json::json;

/// Run `overview`. Example: -> "# NMK 概览 · w\n\n## NS Main（main）\n- 主对话 c-main：休眠 ·
/// 待确认 1 · 在途 2\n\n| M | 进程 | K | 未读 | 在途 | 标记 |\n…".
pub(super) fn run(view: &View, panel: Option<&str>) -> Handled {
    if panel.is_some() {
        return Err(refuse(
            "`overview --panel` is not in this build; `overview --markdown` prints the page",
        ));
    }
    let name = view.workspace.file_name().map_or_else(
        || view.workspace.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let mut md = format!("# NMK 概览 · {name}\n");
    if let Some(reason) = &view.paused {
        md.push_str(&format!("\n> ⚠ NMK 已暂停：存储写入失败（{reason}）\n"));
    }
    if let Some(pause) = &view.ledger.environment_pause {
        md.push_str(&format!(
            "\n> ⚠ 工作区暂停：{}（{}）\n",
            pause.reason, pause.reported_by
        ));
    }
    for ns in view.ledger.ns.keys() {
        ns_section(&mut md, view, ns);
    }
    docs_section(&mut md, view);
    Ok(Out {
        json: json!({"markdown": md}),
        text: md,
    })
}

/// One NS: main dialogue, N, the M table, open changes and pending questions.
fn ns_section(md: &mut String, view: &View, ns: &str) {
    let ledger = view.ledger;
    let main = main_agent_id(ns);
    let pending: Vec<_> = ledger
        .questions
        .iter()
        .filter(|(_, question)| question.ns == ns && question.state == QState::Pending)
        .collect();
    let rows = view.m_rows(Some(ns));
    let open: usize = rows.iter().map(|row| row.flights.len()).sum();
    md.push_str(&format!(
        "\n## NS {}（{ns}）\n\n- 主对话 {main}：{} · 待确认 {} · 在途 {open}\n",
        view.ns_label(ns),
        if view.live_of(&main).running {
            "在跑"
        } else {
            "休眠"
        },
        pending.len()
    ));
    for (id, agent) in ledger
        .agents
        .iter()
        .filter(|(_, agent)| agent.ns == ns && agent.role == AgentRole::N)
    {
        let bound = ledger.bound_ms(id);
        md.push_str(&format!(
            "- N {id}「{}」：{} → {}\n",
            agent.label,
            if view.live_of(id).running {
                "在跑"
            } else {
                "休眠"
            },
            if bound.is_empty() {
                "未绑定 M".to_owned()
            } else {
                bound.join(", ")
            }
        ));
    }
    if !rows.is_empty() {
        md.push_str("\n| M | 进程 | K | 未读 | 在途 | 标记 |\n|---|---|---|---|---|---|\n");
        for row in &rows {
            let marks: Vec<String> = fmt::marks(row)
                .into_iter()
                .map(|mark| mark.split('：').next().unwrap_or_default().to_owned())
                .collect();
            md.push_str(&format!(
                "| {}「{}」 | {} | {} | {} | {} | {} |\n",
                row.id,
                row.label,
                fmt::process(row.live, row.stopped_by_main),
                row.ks.len(),
                row.unread,
                row.flights.len(),
                marks.join(" ")
            ));
        }
        let flights: Vec<String> = rows
            .iter()
            .flat_map(|row| {
                row.flights
                    .iter()
                    .map(move |flight| fmt::flight(view, flight, row.stall))
            })
            .collect();
        if !flights.is_empty() {
            md.push_str("\n### 在途变更\n\n");
            for line in flights {
                md.push_str(&format!("- {line}\n"));
            }
        }
    }
    if !pending.is_empty() {
        md.push_str("\n### 待确认\n\n");
        for (id, question) in pending {
            md.push_str(&format!(
                "- {id} {}{}：{}\n",
                question.asker.id(),
                question
                    .change
                    .as_deref()
                    .map_or(String::new(), |change| format!(" · {change}")),
                question.text
            ));
        }
    }
}

/// The unfinished document tree as a nested list with owners and open changes.
fn docs_section(md: &mut String, view: &View) {
    if !view.loaded {
        md.push_str("\n## 文档\n\n（文档树还没加载）\n");
        return;
    }
    let rows = rows(view.requirements, view.ledger, view.graph);
    let shown = visible(&rows, |row| row.unfinished());
    md.push_str("\n## 文档（未完成）\n\n");
    for (_, row) in rows.iter().enumerate().filter(|(at, _)| shown[*at]) {
        let owner = row.owner.as_ref().map_or("未指定 M".to_owned(), |owner| {
            if owner.inherited {
                format!("{}（继承自 {}）", owner.m, owner.at)
            } else {
                owner.m.clone()
            }
        });
        let changes: Vec<String> = row
            .flights
            .iter()
            .map(|flight| format!("{} {}", flight.change, fmt::state(&flight.state)))
            .collect();
        md.push_str(&format!(
            "{}- {}{} `{}` · {owner}{}\n",
            "  ".repeat(row.depth),
            if row.reference { "↗ " } else { "" },
            row.title,
            row.node,
            if changes.is_empty() {
                String::new()
            } else {
                format!(" · {}", changes.join("、"))
            }
        ));
    }
}
