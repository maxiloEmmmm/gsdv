//! The main dialogue's commands: what the user agreed to in its conversation (`ns|n|m new|rename`,
//! `ns remove`, `m stop|start`, [`super::hand`]: assign, bind, [`super::listing`]), answer ([`super::answer`]), withdraw, and
//! the document commands it shares with N ([`super::doc`]).
use super::{
    Caller, Handled, Later, Out, answer, doc, hand, joint, ledger_error, listing, not_yours, queue,
    refuse,
};
use crate::nmk_cli::{Command, NewWhat};
use crate::nmk_ledger::{AgentRole, main_agent_id};
use crate::nmk_view::Named;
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
        Command::Rename { what, id, name } => rename(rt, caller, what, &id, &name),
        Command::NsRemove { ns } => remove_ns(rt, caller, &ns),
        Command::Bind { n, m } => hand::bind(rt, caller, &n, &m, true),
        Command::Unbind { n, m } => hand::bind(rt, caller, &n, &m, false),
        Command::Answer { id, body } => answer::run(rt, caller, id, body, later),
        Command::Withdraw { id, reason } => withdraw(rt, caller, &id, &reason),
        Command::Assign { node, to } => hand::assign(rt, caller, &node, to),
        Command::Activate { node, on } => hand::activate(rt, caller, &node, on),
        Command::Joint { step, parts } => joint::run(rt, caller, &step, &parts),
        Command::Listing { items, on } => listing::run(rt, caller, items, on),
        Command::QueueFirst { job } => queue::first(rt, caller, &job),
        Command::QueueStop { stop } => queue::stop(rt, caller, stop),
        Command::MStop { m, force } => m_stop(rt, caller, &m, force),
        Command::MStart { m } => m_start(rt, caller, &m),
        other => Err(not_yours(&other, caller)),
    }
}

/// `ns|n|m new NAME`: created at once, the user agreed in the conversation. Example: (c-main, M,
/// "billing") -> "新建了 m2「billing」"; (c-main, Ns, "ops"), removed before -> "NS ops 回来了…".
fn create(rt: &mut WorkspaceRuntime, caller: &Caller, what: NewWhat, name: &str) -> Handled {
    let (id, text) = match what {
        NewWhat::Ns => {
            let new = rt
                .nmk_new_ns(caller.index, (name, ""), &caller.agent)
                .map_err(refuse)?;
            let main = main_agent_id(&new.id);
            let text = match new.back {
                true => format!(
                    "NS {} 之前移除过，现在连同它的文档、M 和对话一起回来了，主对话 {main}",
                    new.id
                ),
                false => format!("新建了 NS {}，主对话 {main}", new.id),
            };
            (new.id, text)
        }
        NewWhat::N | NewWhat::M => {
            let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
            let role = match what {
                NewWhat::N => AgentRole::N,
                _ => AgentRole::M,
            };
            let id = ledger
                .add_agent(&caller.ns, role, name)
                .map_err(ledger_error)?;
            let text = format!("新建了 {id}「{}」", ledger.label_of(&id));
            (id, text)
        }
    };
    Ok(Out {
        text,
        json: json!({"created": id}),
    })
}

/// `ns|n|m rename ID NAME`: the caller's own NS, or an M or N of it, is called something else; IDs,
/// branches, sessions and files stay. Example: (c-main, M, "m1", "billing") -> "m1 改名为「billing」";
/// (c-main, Ns, "search", …) -> refused, that is c-search's.
fn rename(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    what: NewWhat,
    id: &str,
    name: &str,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let of = match what {
        NewWhat::Ns => {
            let ns = ledger.find_ns(id).map_err(ledger_error)?;
            if ns != caller.ns {
                return Err(refuse(format!(
                    "NS {ns} is renamed by its own main dialogue ({}) or by the user on its tab",
                    main_agent_id(ns)
                )));
            }
            Named::Ns(ns.to_owned())
        }
        NewWhat::N | NewWhat::M => {
            let role = match what {
                NewWhat::N => AgentRole::N,
                _ => AgentRole::M,
            };
            own(rt, caller, id, role)?;
            Named::Agent(id.to_owned())
        }
    };
    let kept = rt
        .nmk_rename(caller.index, &of, name, &caller.agent)
        .map_err(refuse)?;
    let text = match &of {
        Named::Ns(ns) => format!("NS {ns} 改名为「{kept}」，ID 还是 {ns}"),
        Named::Agent(id) => format!("{id} 改名为「{kept}」"),
    };
    Ok(Out {
        text,
        json: json!({"renamed": id, "name": kept}),
    })
}

/// `ns remove NS`: another NS goes, its agents stop. Example: (c-ops, "Main") -> "NS「Main」移除了…";
/// with c3 of it in development -> refused, naming c3; its own -> refused.
fn remove_ns(rt: &mut WorkspaceRuntime, caller: &Caller, ns: &str) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let ns = ledger.find_ns(ns).map_err(ledger_error)?.to_owned();
    if ns == caller.ns {
        return Err(refuse(
            "你自己的 NS 不能由你移除：请用户在它的标签上右键移除，或对别的 NS 的主对话说",
        ));
    }
    let name = rt
        .nmk_remove_ns(caller.index, &ns, &caller.agent)
        .map_err(refuse)?;
    Ok(Out {
        text: format!(
            "NS「{name}」移除了，它的 agent 都停了；文档、分支和对话都还在，`ns new {ns}` 让它回来"
        ),
        json: json!({"removed": ns}),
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

/// The agent must be of the caller's NS, e.g. ("m1" of NS main, c-main, M) -> Ok; m3 of NS search ->
/// Err("m3 is not an M of NS main").
fn own(rt: &WorkspaceRuntime, caller: &Caller, id: &str, role: AgentRole) -> Result<(), Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    match ledger.agents.get(id) {
        Some(agent) if agent.role == role && agent.ns == caller.ns => Ok(()),
        _ => Err(refuse(format!(
            "{id} is not an {} of NS {}",
            role.title(),
            caller.ns
        ))),
    }
}

/// `m stop M [--force]`: the M stops now with its K; with open changes only when the user agreed
/// (`--force`). Example: m1 idle -> "m1 已停"; m1 with c34 open -> refused, naming c34 and what
/// stopping does to it; with --force -> stopped.
fn m_stop(rt: &mut WorkspaceRuntime, caller: &Caller, m: &str, force: bool) -> Handled {
    own(rt, caller, m, AgentRole::M)?;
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
    own(rt, caller, m, AgentRole::M)?;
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
