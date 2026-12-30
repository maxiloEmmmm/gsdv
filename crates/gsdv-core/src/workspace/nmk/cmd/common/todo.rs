//! `todo [--ns NS | --all]`: what is left to do ([`crate::nmk_read::todo`]), in groups with
//! their counts on the first line. By default an M sees its own, a K its M's, an N and a main
//! dialogue their NS.
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_ledger::AgentRole;
use crate::nmk_read::{Todo, TodoScope, TodoStep, todo};
use serde_json::json;

/// Run `todo`. Example: m1 -> "待办 · m1 的 · 没开工 1 · 等前置 1 · 没人做的变更 0 · 在做 1 ·
/// 没有 M 0\n没开工的 step：\n  shop#p1/t1/a1「导出」 · m1\n…".
pub(super) fn run(view: &View, ns: Option<&str>, all: bool) -> Handled {
    if !view.loaded {
        return Err(refuse(
            "the documents are not loaded yet: try again in a moment",
        ));
    }
    let named = match (ns, view.caller.role) {
        (None, AgentRole::M) => None,
        _ => Some(view.ns(ns).map_err(refuse)?),
    };
    let (scope, title) = match &named {
        _ if all => (TodoScope::All, "全部 NS".to_owned()),
        None => (
            TodoScope::M(&view.caller.agent),
            format!("{} 的", view.caller.agent),
        ),
        Some(ns) => (TodoScope::Ns(ns), format!("NS {}", view.ns_label(ns))),
    };
    let found = todo(view.ledger, view.requirements, view.graph, scope);
    Ok(Out {
        text: text(view, &found, &title),
        json: json!({"scope": title, "todo": found}),
    })
}

/// The reply text: counts, then each group that has something. Example: nothing left -> the
/// counts line alone.
fn text(view: &View, todo: &Todo, title: &str) -> String {
    let mut text = format!(
        "待办 · {title} · 没开工 {} · 等前置 {} · 没人做的变更 {} · 在做 {} · 没有 M {}{}",
        todo.not_started.len(),
        todo.waiting.len(),
        todo.unclaimed.len(),
        todo.working.len(),
        todo.unowned.len(),
        match todo.inactive.len() {
            0 => String::new(),
            count => format!(" · 未激活 {count}"),
        }
    );
    let mut group = |head: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            text.push_str(&format!("\n{head}：\n  {}", lines.join("\n  ")));
        }
    };
    let steps = |steps: &[TodoStep]| steps.iter().map(step).collect::<Vec<_>>();
    let flights = |flights: &[crate::nmk_read::Flight]| {
        flights
            .iter()
            .map(|one| {
                let line = fmt::flight(view, one, false);
                match view.joint(&one.node) {
                    Some(joint) => format!("{line} · {}", joint.words()),
                    None => line,
                }
            })
            .collect::<Vec<_>>()
    };
    group(
        "没开工的 step（归属的 M 用 `start` 开）",
        steps(&todo.not_started),
    );
    group("等前置的 step", steps(&todo.waiting));
    group("没有 K 的变更", flights(&todo.unclaimed));
    group("在做的变更", flights(&todo.working));
    group(
        "没有 M 的 step（主对话 `assign NODE M`）",
        steps(&todo.unowned),
    );
    group(
        "未激活的 step（用户说开始做，再 `activate NODE`）",
        steps(&todo.inactive),
    );
    text
}

/// One step on one line, e.g. "shop#p1/t1/b2「退款」 · m1 · 等 shop#p1/t1/a1".
fn step(step: &TodoStep) -> String {
    let mut line = format!("{}「{}」", step.node, step.title);
    if let Some(m) = &step.m {
        line.push_str(&format!(" · {m}"));
    }
    if !step.waits.is_empty() {
        line.push_str(&format!(" · 等 {}", step.waits.join("、")));
    }
    if step.no_case {
        line.push_str(" · 缺验收 case");
    }
    if step.no_joint_case {
        line.push_str(" · 缺联合验收的 case");
    }
    if let Some(joint) = &step.joint {
        line.push_str(&format!(" · {}", joint.words()));
    }
    line
}
