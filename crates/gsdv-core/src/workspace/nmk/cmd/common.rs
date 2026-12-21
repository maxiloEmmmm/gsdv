//! The read-only commands every role runs (a K with `--as`): rules, whoami, status, changes,
//! change, docs, questions, question, log, overview.
use super::{Caller, Handled, Out, not_implemented, refuse};
use crate::nmk_cli::Command;
use crate::nmk_ledger::AgentRole;
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;

/// Whether the command is one of these, e.g. Whoami -> true, Inbox -> false.
pub(super) fn owns(command: &Command) -> bool {
    matches!(
        command,
        Command::Rules
            | Command::Whoami
            | Command::Status { .. }
            | Command::Changes { .. }
            | Command::Change { .. }
            | Command::Docs { .. }
            | Command::Questions { .. }
            | Command::Question { .. }
            | Command::Log { .. }
            | Command::Overview { .. }
    )
}

/// Run a read-only command for `caller`. Example: Whoami from m1 with `--as k13` -> "你是
/// m1:k13（K · m1 的 subagent · NS Main）…".
pub(super) fn handle(rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::Rules => Ok(rules(caller)),
        Command::Whoami => whoami(rt, caller),
        other => Err(not_implemented(&other)),
    }
}

/// `rules`: the caller's role rules from the gsdv-wf-view skill (a K's with `--as`).
/// Example: m1 -> m.md; m1 `--as k13` -> k.md.
fn rules(caller: &Caller) -> Out {
    let text = match caller.k {
        Some(_) => crate::nmk_ledger::K_RULES,
        None => caller.role.rules(),
    };
    Out {
        text: text.trim_end().to_owned(),
        json: json!({ "rules": text }),
    }
}

/// `whoami`: who gsdv takes the caller for, its NS and the workspace.
/// Example: c-main -> "你是 c-main：NS Main 的主对话（角色 c）\n工作区 /w".
fn whoami(rt: &WorkspaceRuntime, caller: &Caller) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let agent = ledger
        .agents
        .get(&caller.agent)
        .ok_or_else(|| refuse(format!("{} is not in the ledger", caller.agent)))?;
    let ns = ledger
        .ns
        .get(&caller.ns)
        .map_or_else(|| caller.ns.clone(), |ns| ns.label.clone());
    let (role, who) = match (&caller.k, agent.role) {
        (Some(k), _) => (
            "k",
            format!(
                "你是 {}:{k}：{} 的 subagent K，属于 NS「{ns}」",
                caller.agent, caller.agent
            ),
        ),
        (None, AgentRole::Main) => (
            "c",
            format!("你是 {}：NS「{ns}」的主对话（角色 c）", caller.agent),
        ),
        (None, role) => (
            role.as_str(),
            format!(
                "你是 {}：{}「{}」，属于 NS「{ns}」（角色 {}）",
                caller.agent,
                role.title(),
                agent.label,
                role.as_str()
            ),
        ),
    };
    let workspace = rt.slots[caller.index].data.path.clone();
    let paused = rt.workspace_store_paused.borrow().clone();
    let mut text = format!("{who}\n工作区 {}", workspace.display());
    if let Some(reason) = &paused {
        text.push_str(&format!("\nNMK 已暂停：工作区存储写入失败（{reason}）"));
    }
    Ok(Out {
        text,
        json: json!({
            "agent": caller.agent,
            "k": caller.k,
            "name": caller.name(),
            "role": role,
            "label": agent.label,
            "ns": caller.ns,
            "ns_label": ns,
            "workspace": workspace,
            "paused": paused,
        }),
    })
}
