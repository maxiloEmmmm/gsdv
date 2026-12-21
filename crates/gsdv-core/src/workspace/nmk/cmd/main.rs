//! The main dialogue's commands: propose, answer, withdraw, assign, `m stop|start`, cancel, and
//! the document commands it shares with N (spec, submit).
use super::{Caller, Handled, Out, not_implemented, not_yours, refuse};
use crate::nmk_cli::Command;
use crate::workspace::nmk::{StopM, WorkspaceRuntime};
use serde_json::json;

/// Run a main-dialogue command. Example: `m stop m1` -> m1 stopped; `propose bind n1 m2 "…"`
/// -> not implemented in this build; `inbox` -> refused (not a command of the main dialogue).
pub(super) fn handle(rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::MStop { m } => m_stop(rt, caller, &m),
        Command::MStart { m } => m_start(rt, caller, &m),
        Command::Submit {
            kind,
            node,
            text,
            m,
        } => {
            let change = rt
                .nmk_ledger_mut(caller.index)
                .map_err(refuse)?
                .request(
                    &caller.agent,
                    &node,
                    kind,
                    &text,
                    m.as_deref(),
                    crate::file_sink::now_ms(),
                )
                .map_err(|error| refuse(error.to_string()))?;
            Ok(Out {
                text: format!("已提交 {kind} {node}：{change}"),
                json: json!({ "change": change }),
            })
        }
        Command::Propose { .. }
        | Command::Answer { .. }
        | Command::Withdraw { .. }
        | Command::Assign { .. }
        | Command::Cancel { .. }
        | Command::SpecEdit { .. }
        | Command::SpecAddStep { .. }
        | Command::SpecAddTask { .. }
        | Command::SpecAddProject { .. }
        | Command::SpecInit { .. }
        | Command::SpecDrop { .. } => Err(not_implemented(&command)),
        other => Err(not_yours(&other, caller)),
    }
}

/// The M must be of the caller's NS, e.g. ("m1" of NS main, c-main) -> Ok; m3 of NS search ->
/// Err("m3 is not an M of NS main").
fn own_m(rt: &WorkspaceRuntime, caller: &Caller, m: &str) -> Result<(), Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    match ledger.agents.get(m) {
        Some(agent) if agent.role == crate::nmk_ledger::AgentRole::M && agent.ns == caller.ns => {
            Ok(())
        }
        _ => Err(refuse(format!("{m} is not an M of NS {}", caller.ns))),
    }
}

/// `m stop M`: stop the M and its K; with open changes the user confirms first (a pending
/// question; confirming stops it with force). Example: m1 without open changes -> "m1 已停";
/// with c34 -> "m1 还有在途变更 c34：已请用户确认（d3）".
fn m_stop(rt: &mut WorkspaceRuntime, caller: &Caller, m: &str) -> Handled {
    own_m(rt, caller, m)?;
    match rt.nmk_stop_m(caller.index, m, false).map_err(refuse)? {
        StopM::Stopped => Ok(Out {
            text: format!("{m} 已停（它的 K 一起停了）；`m start {m}` 再启动"),
            json: json!({ "stopped": m }),
        }),
        StopM::NeedsConfirm(open) => {
            let text = format!(
                "{m} 还有在途变更 {}，停掉会连带停掉做它们的 K",
                open.join("、")
            );
            let question = rt
                .nmk_ledger_mut(caller.index)
                .map_err(refuse)?
                .ask_stop_m(m, &text, crate::file_sink::now_ms())
                .map_err(|error| refuse(error.to_string()))?;
            Ok(Out {
                text: format!("{text}：已请用户确认（{question}），确认后强制停"),
                json: json!({ "confirm": question, "open": open }),
            })
        }
    }
}

/// `m start M`: start a stopped M again; it comes back to its inbox. Example: m1 -> "m1 已启动".
fn m_start(rt: &mut WorkspaceRuntime, caller: &Caller, m: &str) -> Handled {
    own_m(rt, caller, m)?;
    rt.nmk_start_m(caller.index, m).map_err(refuse)?;
    Ok(Out {
        text: format!("{m} 已启动"),
        json: json!({ "started": m }),
    })
}
