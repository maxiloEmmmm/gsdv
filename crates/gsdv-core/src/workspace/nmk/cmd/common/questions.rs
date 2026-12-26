//! `questions [--ns NS] [--mine] [--all]` and `question D`: the user's pending items (待确认)
//! with asker, change, options and age; one item in full with its detail and its change.
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_ledger::{AgentRole, Answerer, Asker, QKind, QState, Question};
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
    // An N's document may have items of an M of another NS.
    let ns = ns.filter(|_| !(mine && caller.role == AgentRole::N));
    let is_mine = |id: &str, question: &Question| match (&question.asker, &caller.k) {
        (Asker::K { m, label }, Some(k)) => *m == caller.agent && label == k,
        (_, Some(_)) => false,
        // A main dialogue and an N ask nothing here: theirs are those they answer, and those they
        // talk over with the user still, whoever a new click would open.
        _ if caller.role != AgentRole::M => {
            answerer(view, question) == caller.agent
                || view.ledger.talker(id) == Some(caller.agent.as_str())
        }
        (Asker::M { id }, None) => *id == caller.agent,
        (Asker::K { m, .. }, None) => *m == caller.agent,
        (Asker::Gsdv, None) => false,
    };
    let picked: Vec<(&String, &Question)> = view
        .ledger
        .questions
        .iter()
        .filter(|(_, question)| ns.as_deref().is_none_or(|ns| question.ns == ns))
        .filter(|(_, question)| all || question.state == QState::Pending)
        .filter(|(id, question)| !mine || is_mine(id, question))
        .collect();
    let scope = match &ns {
        Some(ns) => format!("NS {}", view.ns_label(ns)),
        None if all => "全部 NS（含已关闭）".to_owned(),
        None => "全部 NS".to_owned(),
    };
    let whose = if mine {
        match &caller.k {
            Some(_) => format!(" · {} 的", caller.name()),
            None if caller.role != AgentRole::M => format!(" · 归 {} 的", caller.agent),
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
        .map(|(id, question)| json!({"id": id, "answerer": answerer(view, question), "question": question}))
        .collect();
    Ok(Out {
        text,
        json: json!({"questions": listed}),
    })
}

/// Run `question D`. Example: "d3" -> "d3 · NS Main · 待确认 · 12 分钟前\n提问 m1:k13 · 归 n3 ·
/// 变更 c34（开发中 · …）\n问题：只要 CSV？\n选项：1. CSV  2. Excel · 推荐 CSV\n说明：\n…".
pub(super) fn one(view: &View, id: &str) -> Handled {
    let question = view
        .ledger
        .questions
        .get(id)
        .ok_or_else(|| refuse(format!("no question {id:?}; `questions --all` lists them")))?;
    let mut text = format!(
        "{id} · NS {} · {} · {}",
        view.ns_label(&question.ns),
        fmt::question_state(&question.state),
        fmt::ago(view.now, question.at)
    );
    text.push_str(&format!("\n提问 {}", question.asker.id()));
    if question.state == QState::Pending {
        text.push_str(&format!(" · 归 {}", answerer(view, question)));
    }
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
        json: json!({"id": id, "answerer": answerer(view, question), "question": question}),
    })
}

/// One pending item on one line, e.g. "d3 m1:k13 · c34 · 只要 CSV？· 选项 CSV / Excel ·
/// 推荐 CSV · 12 分钟前"; a closed one ends with its outcome.
fn line(view: &View, id: &str, question: &Question) -> String {
    let mut line = id.to_owned();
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

/// Who answers a question, e.g. "n3"; an N there is not yet -> "shop#p1/t1 的 N（还没有）".
fn answerer(view: &View, question: &Question) -> String {
    let docs = view.loaded.then_some(view.requirements);
    match view.ledger.answerer(question, docs) {
        Answerer::Agent(id) => id,
        Answerer::NewN(document) => format!("{document} 的 N（还没有）"),
    }
}

/// A question kind in words, e.g. Route {shop#p1/t1} -> "指定 M：shop#p1/t1 还没有 M".
fn kind(kind: &QKind) -> String {
    match kind {
        QKind::Ask => "提问".to_owned(),
        QKind::Gate => "工作区前提".to_owned(),
        QKind::Route { node } => format!("指定 M：{node} 还没有 M"),
    }
}
