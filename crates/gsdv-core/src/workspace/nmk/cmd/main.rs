//! The main dialogue's commands: what the user agreed to in its conversation (`ns|n|m new`,
//! `m stop|start`, [`super::hand`]: assign, bind, [`super::listing`]), answer ([`super::answer`]), withdraw, and
//! the document commands it shares with N ([`super::doc`]).
use super::{
    Caller, Handled, Later, Out, answer, doc, hand, ledger_error, listing, not_yours, refuse,
};
use crate::nmk_cli::{Command, NewWhat};
use crate::nmk_ledger::{AgentRole, MAIN_NS, main_agent_id};
use crate::workspace::nmk::{StopM, WorkspaceRuntime};
use serde_json::json;

/// Run a main-dialogue command; a document command takes the reply (`later`) and answers
/// through it ([`super::doc`]). Example: `m new billing` -> "新建了 m2「billing」"; `inbox`
/// -> refused (not a command of the main dialogue).
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    if doc::owns(&command) {
        let Some(later) = later.take() else {
            return Err(refuse("this reply cannot wait"));
        };
        doc::handle(rt, caller, command, later);
        return Ok(Out {
            text: String::new(),
            json: json!({}),
        });
    }
    match command {
        Command::New { what, name } => create(rt, caller, what, &name),
        Command::Bind { n, m } => hand::bind(rt, caller, &n, &m, true),
        Command::Unbind { n, m } => hand::bind(rt, caller, &n, &m, false),
        Command::Answer { id, body } => answer::run(rt, caller, id, body, later),
        Command::Withdraw { id, reason } => withdraw(rt, caller, &id, &reason),
        Command::Assign { node, to } => hand::assign(rt, caller, &node, to),
        Command::Activate { node, on } => hand::activate(rt, caller, &node, on),
        Command::Listing { items, on } => listing::run(rt, caller, items, on),
        Command::MStop { m, force } => m_stop(rt, caller, &m, force),
        Command::MStart { m } => m_start(rt, caller, &m),
        other => Err(not_yours(&other, caller)),
    }
}

/// `ns|n|m new NAME`: created at once, the user agreed in the conversation. A new NS is made by NS
/// Main's main dialogue. Example: (c-main, M, "billing") -> "新建了 m2「billing」"; (c-shop, Ns, …)
/// -> refused.
fn create(rt: &mut WorkspaceRuntime, caller: &Caller, what: NewWhat, name: &str) -> Handled {
    if what == NewWhat::Ns && caller.ns != MAIN_NS {
        return Err(refuse(
            "a new NS is created by NS Main's main dialogue (c-main)",
        ));
    }
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let (id, text) = match what {
        NewWhat::Ns => {
            ledger.add_ns(name, name).map_err(ledger_error)?;
            let main = main_agent_id(name);
            (name.to_owned(), format!("新建了 NS {name}，主对话 {main}"))
        }
        NewWhat::N | NewWhat::M => {
            let role = match what {
                NewWhat::N => AgentRole::N,
                _ => AgentRole::M,
            };
            let id = ledger
                .add_agent(&caller.ns, role, name)
                .map_err(ledger_error)?;
            let text = format!("新建了 {id}「{name}」");
            (id, text)
        }
    };
    Ok(Out {
        text,
        json: json!({"created": id}),
    })
}

/// `withdraw D REASON`: the main dialogue takes back a pending item of its NS; its asker is told by
/// mail. Example: ("d3", "先不拆") -> "已撤回 d3".
fn withdraw(rt: &mut WorkspaceRuntime, caller: &Caller, id: &str, reason: &str) -> Handled {
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    if ledger.questions.get(id).is_some_and(|q| q.ns != caller.ns) {
        return Err(refuse(format!("{id} belongs to another NS")));
    }
    let seq = ledger
        .withdraw(id, &caller.agent, reason, at)
        .map_err(ledger_error)?;
    Ok(Out {
        text: format!("已撤回 {id}"),
        json: json!({"question": id, "withdrawn": true, "mail": seq}),
    })
}

/// The M must be of the caller's NS, e.g. ("m1" of NS main, c-main) -> Ok; m3 of NS search ->
/// Err("m3 is not an M of NS main").
fn own_m(rt: &WorkspaceRuntime, caller: &Caller, m: &str) -> Result<(), Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    match ledger.agents.get(m) {
        Some(agent) if agent.role == AgentRole::M && agent.ns == caller.ns => Ok(()),
        _ => Err(refuse(format!("{m} is not an M of NS {}", caller.ns))),
    }
}

/// `m stop M [--force]`: the M stops now with its K; with open changes only when the user agreed
/// (`--force`). Example: m1 idle -> "m1 已停"; m1 with c34 open -> refused, naming c34 and what
/// stopping does to it; with --force -> stopped.
fn m_stop(rt: &mut WorkspaceRuntime, caller: &Caller, m: &str, force: bool) -> Handled {
    own_m(rt, caller, m)?;
    match rt
        .nmk_stop_m(caller.index, m, force, "stopped by main")
        .map_err(refuse)?
    {
        StopM::Stopped => Ok(Out {
            text: format!("{m} 已停（连同它的 K）；gsdv 不会自己再拉起它，`m start {m}` 重新启动"),
            json: json!({"m": m, "stopped": true}),
        }),
        StopM::NeedsConfirm(open) => Err(refuse(format!(
            "{m} 还有在途变更 {}：停掉它会连带停掉它的 K，在途工作停在原地。先问用户，用户同意后 `m stop {m} --force`",
            open.join("、")
        ))),
    }
}

/// `m start M`: the M is no longer stopped and runs again (its saved session, back to its
/// inbox). Example: m1 stopped -> "m1 已启动…"; before gsdv checked its git identity -> "m1
/// 等 gsdv 查完…".
fn m_start(rt: &mut WorkspaceRuntime, caller: &Caller, m: &str) -> Handled {
    own_m(rt, caller, m)?;
    let started = rt.nmk_start_m(caller.index, m).map_err(refuse)?;
    Ok(Out {
        text: if started {
            format!("{m} 已启动（接着它保存的会话）")
        } else {
            format!(
                "{m} 等 gsdv 查完测试机租约和 git 身份后自己启动；查不过就不启动，`status` 写明原因"
            )
        },
        json: json!({"m": m, "started": started}),
    })
}
