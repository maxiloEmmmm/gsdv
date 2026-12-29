//! Handing documents to an M, once the user agreed: `assign` in a main dialogue's or N's own
//! conversation, the answer to a "which M" 待确认; whether they are worked on (`activate`); and the
//! N–M bindings. Whichever way a node gets
//! its M, it is [`crate::nmk_ledger::Ledger::assign`] and one mail with the steps to do.
use super::{Caller, Handled, Out, ledger_error, refuse};
use crate::nmk_cli::AssignTo;
use crate::nmk_ledger::{AgentRole, Pick, Reach};
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;

/// `assign NODE M | --new NAME`: the node and the nodes under it belong to M (of the caller's NS,
/// created by --new) from now on, a step-level assignment overriding its task's; pending "which M"
/// items under it are answered with it. An N hands over only what no M owns yet in its NS. Example:
/// ("shop#p1", M("m2")) -> "shop#p1 和它下面的文档归 m2：…；3 个没完成的 step 已发信给它";
/// ("shop#p1/t1", New("导出")) -> "新建了 m3「导出」。shop#p1/t1 和它下面的文档归 m3：…".
pub(super) fn assign(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    node: &str,
    to: AssignTo,
) -> Handled {
    let node = rt
        .nmk_spec_target(caller.index, node)
        .map_err(refuse)?
        .spec_id;
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    if caller.role == AgentRole::N {
        if let Some(m) = ledger.owner_of(&node) {
            return Err(refuse(format!(
                "{node} already belongs to {m}: only the main dialogue hands it to another M"
            )));
        }
        if let Some(ns) = ledger.ns_home(&node).filter(|ns| *ns != caller.ns) {
            return Err(refuse(format!(
                "{node} belongs to NS {ns}: its main dialogue hands it over"
            )));
        }
    }
    let (m, mut text) = match to {
        AssignTo::M(m) => (m, String::new()),
        AssignTo::New(name) => {
            let m = ledger
                .add_agent(&caller.ns, AgentRole::M, &name)
                .map_err(ledger_error)?;
            let text = format!("新建了 {m}「{}」。", ledger.label_of(&m));
            (m, text)
        }
    };
    let ns = &ledger.agent_as(&m, AgentRole::M).map_err(ledger_error)?.ns;
    if *ns != caller.ns {
        return Err(refuse(format!("{m} belongs to NS {ns}")));
    }
    let settled = ledger.assign(&node, &m, at).map_err(ledger_error)?;
    ledger.dispatch(&node, &caller.agent, Reach::All, at);
    let listed = hand_over(rt, caller, &node, &m, at)?;
    let idle = rt
        .nmk_ledger(caller.index)
        .is_ok_and(|ledger| !ledger.active(&node));
    text.push_str(&format!(
        "{node} 和它下面的文档归 {m}：之后的文档变更发给 {m}"
    ));
    if !settled.is_empty() {
        text.push_str(&format!("；待确认 {} 一并结了", settled.join("、")));
    }
    text.push_str(&handed_over(listed));
    if listed == 0 && idle {
        text.push_str(&format!(
            "。{node} 未激活，{m} 不会开工：用户说开始做时 `activate {node}`"
        ));
    }
    Ok(Out {
        text,
        json: json!({"node": node, "m": m, "settled": settled, "listed": listed}),
    })
}

/// One mail to M `m` with the steps under `node` that it can begin now
/// ([`WorkspaceRuntime::nmk_send_steps`]). Example: ("shop#p1", "m2") with two to do -> 2.
fn hand_over(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    node: &str,
    m: &str,
    at: u64,
) -> Result<usize, Out> {
    rt.nmk_send_steps(caller.index, node, m, &format!("{node} 归你了"), at)
        .map_err(refuse)
}

/// `activate NODE` / `deactivate NODE` (`on`), as the user said in the caller's conversation: the
/// node of its NS and everything under it begins, or is left alone. Example: (n1, "shop#p1/t1",
/// true) with m1 its M and two steps -> "shop#p1/t1 和它下面的开始做：m1 收到 2 个 step"; (…, false)
/// with c1 open -> "… 先不做；c1 停手，分支和做到一半的东西都留着". What was begun before is dispatched by the caller
/// now, without a mail.
pub(super) fn activate(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    node: &str,
    on: bool,
) -> Handled {
    let node = rt
        .nmk_spec_target(caller.index, node)
        .map_err(refuse)?
        .spec_id;
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    if let Some(ns) = ledger.ns_home(&node).filter(|ns| *ns != caller.ns) {
        return Err(refuse(format!(
            "{node} belongs to NS {ns}: say it to its main dialogue or N"
        )));
    }
    let done = rt
        .nmk_set_active(caller.index, &node, on, Some(&caller.agent))
        .map_err(refuse)?;
    let mut text = match on {
        true if done.again => {
            format!("{node} 和它下面的本来就在做，不再发信给 M；它们之后提的待确认归你谈")
        }
        true => format!("{node} 和它下面的开始做，以后加的也是"),
        false => format!("{node} 和它下面的先不做：文档还在，M 不会开工"),
    };
    for (m, listed) in &done.handed {
        text.push_str(&format!("；{m} 收到 {listed} 个 step"));
    }
    if !done.no_case.is_empty() {
        text.push_str(&format!(
            "；{}还没有验收 case，先不开工，写上就自动开始",
            done.no_case.concat()
        ));
    }
    if !done.halted.is_empty() {
        let halted = done.halted.join("、");
        text.push_str(&format!("；{halted} 停手，分支和做到一半的东西都留着"));
    }
    for hint in &done.hints {
        text.push('\n');
        text.push_str(hint);
    }
    Ok(Out {
        text,
        json: json!({"node": node, "active": on, "handed": done.handed, "halted": done.halted,
            "no_case": done.no_case}),
    })
}

/// Answer a "which M" item: its M, created when the pick says so, gets the node and one mail with
/// the steps to do. Example: ("d1", Proposed) in an NS without M -> "d1 已答复：新建了 m1「导出」，
/// shop#p1/t1 交给它；2 个没完成的 step 已发信给它".
pub(super) fn answer(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    id: &str,
    pick: Pick,
    at: u64,
) -> Handled {
    let (ledger, docs) = rt.nmk_ledger_and_docs(caller.index).map_err(refuse)?;
    let given = ledger
        .answer_which_m(&caller.agent, id, pick, docs, at)
        .map_err(ledger_error)?;
    let label = ledger.label_of(&given.m).to_owned();
    let listed = hand_over(rt, caller, &given.node, &given.m, at)?;
    let (node, m) = (&given.node, &given.m);
    let mut text = match given.created {
        true => format!("{id} 已答复：新建了 {m}「{label}」，{node} 交给它"),
        false => format!("{id} 已答复：{node} 交给 {m}"),
    };
    text.push_str(&handed_over(listed));
    Ok(Out {
        text,
        json: json!({"question": id, "answered": true, "node": node, "m": m,
            "created": given.created, "settled": given.settled, "listed": listed}),
    })
}

/// The end of a reply that handed steps over, e.g. 3 -> "；3 个没完成的 step 已发信给它"; 0 -> "".
fn handed_over(listed: usize) -> String {
    match listed {
        0 => String::new(),
        n => format!("；{n} 个没完成的 step 已发信给它"),
    }
}

/// `bind N M` / `unbind N M` (`on`) in the caller's NS; an N only for itself. Example: (c-main, n1,
/// m2, true) -> "n1 绑定到 m2"; (n1, n2, m2, …) -> refused.
pub(super) fn bind(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    n: &str,
    m: &str,
    on: bool,
) -> Handled {
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let ns = &ledger.agent_as(n, AgentRole::N).map_err(ledger_error)?.ns;
    if *ns != caller.ns {
        return Err(refuse(format!("{n} belongs to NS {ns}")));
    }
    if caller.role == AgentRole::N && caller.agent != n {
        return Err(refuse(format!(
            "an N binds only itself: `bind {} {m}`",
            caller.agent
        )));
    }
    let text = if on {
        ledger.bind(n, m).map_err(ledger_error)?;
        format!("{n} 绑定到 {m}")
    } else {
        ledger.unbind(n, m).map_err(ledger_error)?;
        format!("{n} 与 {m} 的绑定解除了")
    };
    Ok(Out {
        text,
        json: json!({"n": n, "m": m, "bound": on}),
    })
}
