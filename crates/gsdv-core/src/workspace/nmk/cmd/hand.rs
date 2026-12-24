//! Handing documents to an M, once the user agreed: `assign` in a main dialogue's or N's own
//! conversation, the answer to a "which M" 待确认; and the N–M bindings. Whichever way a node gets
//! its M, it is [`crate::nmk_ledger::Ledger::assign`] and one mail with the steps to do.
use super::{Caller, Handled, Out, ledger_error, refuse};
use crate::nmk_cli::AssignTo;
use crate::nmk_ledger::{AgentRole, MailKind, Pick, at_or_below};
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
        let ns = ledger.ns_of(&node);
        if ns != caller.ns {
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
            let text = format!("新建了 {m}「{name}」。");
            (m, text)
        }
    };
    let ns = &ledger.agent_as(&m, AgentRole::M).map_err(ledger_error)?.ns;
    if *ns != caller.ns {
        return Err(refuse(format!("{m} belongs to NS {ns}")));
    }
    let settled = ledger.assign(&node, &m, at).map_err(ledger_error)?;
    let listed = hand_over(rt, caller, &node, &m, at)?;
    text.push_str(&format!(
        "{node} 和它下面的文档归 {m}：之后的文档变更发给 {m}"
    ));
    if !settled.is_empty() {
        text.push_str(&format!("；待确认 {} 一并结了", settled.join("、")));
    }
    text.push_str(&handed_over(listed));
    Ok(Out {
        text,
        json: json!({"node": node, "m": m, "settled": settled, "listed": listed}),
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
    let label = ledger.agents[&given.m].label.clone();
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

/// One mail to M with the unfinished steps under `node` that are now its own: not ticked, not
/// owned by a more specific M, no open change of another M. Returns how many it lists; none -> no
/// mail. An M not running starts for its mail as usual. Example: assign shop#p1 m2 with a1 open, a2 ticked, a3 assigned to m1
/// -> 1, "shop#p1 归你了，下面 1 个 step 还没完成：\n- shop#p1/t1/a1「导出」\n…".
fn hand_over(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    node: &str,
    m: &str,
    at: u64,
) -> Result<usize, Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let steps: Vec<String> = rt.slots[caller.index]
        .nmk
        .iter()
        .flat_map(|view| &view.requirements)
        .filter(|step| step.kind == crate::data::WorkflowAgentTargetKind::Step && !step.completed)
        .filter(|step| at_or_below(&step.spec_id, node))
        .filter(|step| ledger.owner_of(&step.spec_id) == Some(m))
        .filter_map(|step| {
            let open = ledger
                .changes
                .iter()
                .find(|(_, change)| change.is_open() && change.node == step.spec_id);
            let title = format!("- {}「{}」", step.spec_id, step.label.trim());
            match open {
                None => Some(title),
                Some((id, change)) if change.m == m => Some(format!("{title}（{id} 在途）")),
                Some(_) => None,
            }
        })
        .collect();
    if steps.is_empty() {
        return Ok(0);
    }
    let text = format!(
        "{node} 归你了，下面 {} 个 step 还没完成：\n{}\n要做哪个就 `gsdv nmk start NODE`。",
        steps.len(),
        steps.join("\n")
    );
    rt.nmk_ledger_mut(caller.index)
        .map_err(refuse)?
        .append_mail(m, None, MailKind::Assigned, &text, at)
        .map_err(ledger_error)?;
    Ok(steps.len())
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
