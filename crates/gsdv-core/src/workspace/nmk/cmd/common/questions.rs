//! `questions [--ns NS] [--mine] [--all]` and `question D`: the user's pending items (待确认)
//! with asker, change, options and age; one item in full with its detail and its change.
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_ledger::{Asker, QKind, QState, Question};
use crate::nmk_read::flight;
use serde_json::json;

/// Run `questions`. Example: m1 `questions --mine` -> "待确认 · NS Main · m1 及其 K 的 · 1 项\n
/// d3 m1:k13 · c34 · 只要 CSV？· 选项 CSV / Excel · 推荐 CSV · 12 分钟前".
pub(super) fn run(view: &View, ns: Option<&str>, mine: bool, all: bool) -> Handled {
    let ns = if all {
        None
    } else {
        Some(view.ns(ns).map_err(refuse)?)
    };
    let caller = view.caller;
    let is_mine = |question: &Question| match (&question.asker, &caller.k) {
        (Asker::K { m, label }, Some(k)) => *m == caller.agent && label == k,
        (_, Some(_)) => false,
        (Asker::M { id } | Asker::Main { id }, None) => *id == caller.agent,
        (Asker::K { m, .. }, None) => *m == caller.agent,
        (Asker::Gsdv, None) => false,
    };
    let picked: Vec<(&String, &Question)> = view
        .ledger
        .questions
        .iter()
        .filter(|(_, question)| ns.as_deref().is_none_or(|ns| question.ns == ns))
        .filter(|(_, question)| all || question.state == QState::Pending)
        .filter(|(_, question)| !mine || is_mine(question))
        .collect();
    let scope = match &ns {
        Some(ns) => format!("NS {}", view.ns_label(ns)),
        None => "全部 NS（含已关闭）".to_owned(),
    };
    let whose = if mine {
        match &caller.k {
            Some(_) => format!(" · {} 的", caller.name()),
            None => format!(" · {} 及其 K 的", caller.agent),
        }
    } else {
        String::new()
    };
    let mut text = format!("待确认 · {scope}{whose} · {} 项", picked.len());
    for (id, question) in &picked {
        text.push_str(&format!("\n{}", line(view, id, question)));
    }
    let listed: Vec<_> = picked
        .iter()
        .map(|(id, question)| json!({"id": id, "focus": is_focus(view, id, question), "question": question}))
        .collect();
    Ok(Out {
        text,
        json: json!({"questions": listed}),
    })
}

/// Run `question D`. Example: "d3" -> "d3 · NS Main · 待确认（焦点）· 12 分钟前\n提问 m1:k13 ·
/// 变更 c34（开发中 · …）\n问题：只要 CSV？\n选项：1. CSV  2. Excel · 推荐 CSV\n说明：\n…".
pub(super) fn one(view: &View, id: &str) -> Handled {
    let question = view
        .ledger
        .questions
        .get(id)
        .ok_or_else(|| refuse(format!("no question {id:?}; `questions --all` lists them")))?;
    let focus = is_focus(view, id, question);
    let mut text = format!(
        "{id} · NS {} · {}{} · {}",
        view.ns_label(&question.ns),
        fmt::question_state(&question.state),
        if focus { "（焦点）" } else { "" },
        fmt::ago(view.now, question.at)
    );
    text.push_str(&format!("\n提问 {}", question.asker.id()));
    if let Some(change) = question.change.as_deref() {
        match view.ledger.changes.get(change) {
            Some(record) => text.push_str(&format!(
                " · 变更 {}",
                fmt::flight(view, &flight(view.ledger, change, record), false)
            )),
            None => text.push_str(&format!(" · 变更 {change}")),
        }
    }
    text.push_str(&format!("\n类型 {}", kind(&question.kind)));
    text.push_str(&format!("\n问题：{}", question.text));
    if !question.options.is_empty() {
        let options: Vec<String> = question
            .options
            .iter()
            .enumerate()
            .map(|(at, option)| format!("{}. {option}", at + 1))
            .collect();
        text.push_str(&format!("\n选项：{}", options.join("  ")));
    }
    if let Some(recommend) = &question.recommend {
        text.push_str(&format!("\n推荐：{recommend}"));
    }
    if let Some(detail) = &question.detail {
        text.push_str(&format!("\n说明：\n{}", detail.trim_end()));
    }
    Ok(Out {
        text,
        json: json!({"id": id, "focus": focus, "question": question}),
    })
}

/// One pending item on one line, e.g. "d3 [焦点] m1:k13 · c34 · 只要 CSV？· 选项 CSV / Excel ·
/// 推荐 CSV · 12 分钟前"; a closed one ends with its outcome.
fn line(view: &View, id: &str, question: &Question) -> String {
    let mut line = id.to_owned();
    if is_focus(view, id, question) {
        line.push_str(" [焦点]");
    }
    line.push_str(&format!(" {}", question.asker.id()));
    if let Some(change) = &question.change {
        line.push_str(&format!(" · {change}"));
    }
    match &question.kind {
        QKind::Ask => {}
        other => line.push_str(&format!(" · {}", kind(other))),
    }
    line.push_str(&format!(" · {}", question.text));
    if !question.options.is_empty() {
        line.push_str(&format!(" · 选项 {}", question.options.join(" / ")));
    }
    if let Some(recommend) = &question.recommend {
        line.push_str(&format!(" · 推荐 {recommend}"));
    }
    line.push_str(&format!(" · {}", fmt::ago(view.now, question.at)));
    if question.state != QState::Pending {
        line.push_str(&format!(" · {}", fmt::question_state(&question.state)));
    }
    line
}

/// Whether the question is its NS's focus (the one the Main may answer), e.g. d3 clicked last
/// -> true.
fn is_focus(view: &View, id: &str, question: &Question) -> bool {
    view.ledger
        .ns
        .get(&question.ns)
        .and_then(|ns| ns.focus.as_deref())
        == Some(id)
}

/// A question kind in words, e.g. Proposal Bind {n1, m2} -> "提议：绑定 n1 → m2".
fn kind(kind: &QKind) -> String {
    use crate::nmk_ledger::Proposal;
    match kind {
        QKind::Ask => "提问".to_owned(),
        QKind::Proposal { proposal } => match proposal {
            Proposal::NewNs { id } => format!("提议：新建 NS「{id}」"),
            Proposal::NewN { label } => format!("提议：新建 N「{label}」"),
            Proposal::NewM { label } => format!("提议：新建 M「{label}」"),
            Proposal::Bind { n, m } => format!("提议：绑定 {n} → {m}"),
            Proposal::Unbind { n, m } => format!("提议：解绑 {n} → {m}"),
        },
        QKind::ConfirmStopM { m } => format!("确认停 {m}（还有在途变更）"),
        QKind::Review => "验收".to_owned(),
        QKind::Gate => "工作区前提".to_owned(),
        QKind::Route { node, editor } => {
            format!("指定 M：{node}（{editor} 改的）还没有 M，答 M 的 ID")
        }
    }
}
