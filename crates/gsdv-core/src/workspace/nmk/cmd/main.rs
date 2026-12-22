//! The main dialogue's commands: propose, answer (only the NS's focus, the item the user
//! clicked), withdraw, assign, `m stop|start`, and the document commands it shares with N
//! ([`super::doc`]).
use super::{Caller, Handled, Later, Out, doc, not_yours, refuse};
use crate::nmk_cli::{AnswerBody, Command, Proposal as Asked};
use crate::nmk_ledger::{AgentRole, MAIN_NS, MailKind, Proposal, QKind};
use crate::workspace::nmk::case_ids::Numbered;
use crate::workspace::nmk::doc_route::at_or_below;
use crate::workspace::nmk::plan_spec::snapshot_outdated;
use crate::workspace::nmk::{StopM, WorkspaceRuntime};
use serde_json::json;

/// Run a main-dialogue command; a document command takes the reply (`later`) and answers
/// through it ([`super::doc`]). Example: `propose bind n1 m2 "…"` -> "已提议 d3 …"; `inbox`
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
        Command::Propose { what, reason } => propose(rt, caller, what, &reason),
        Command::Answer { id, body } => answer(rt, caller, id, body, later),
        Command::Withdraw { id, reason } => withdraw(rt, caller, &id, &reason),
        Command::Assign { node, m } => assign(rt, caller, &node, &m),
        Command::MStop { m } => m_stop(rt, caller, &m),
        Command::MStart { m } => m_start(rt, caller, &m),
        other => Err(not_yours(&other, caller)),
    }
}

/// A ledger refusal as a command refusal, e.g. NotFocus -> "d150 is not the focus; …".
fn ledger_error(error: crate::nmk_ledger::LedgerError) -> Out {
    refuse(error.to_string())
}

/// `propose ns|n|m|bind|unbind …`: a 待确认 of the caller's NS that takes effect only when the
/// user confirms it. A new NS is proposed by NS Main's main dialogue. Example: (c-main, M
/// {billing}, "支付单独一个 M") -> "已提议 d3：新建 M「billing」…".
fn propose(rt: &mut WorkspaceRuntime, caller: &Caller, what: Asked, reason: &str) -> Handled {
    let (proposal, desc) = match what {
        Asked::Ns { name } => {
            if caller.ns != MAIN_NS {
                return Err(refuse(
                    "a new NS is proposed by NS Main's main dialogue (c-main)",
                ));
            }
            let desc = format!("新建 NS「{name}」");
            (Proposal::NewNs { id: name }, desc)
        }
        Asked::N { name } => {
            let desc = format!("新建 N「{name}」");
            (Proposal::NewN { label: name }, desc)
        }
        Asked::M { name } => {
            let desc = format!("新建 M「{name}」");
            (Proposal::NewM { label: name }, desc)
        }
        Asked::Bind { n, m } => {
            let desc = format!("把 {n} 绑定到 {m}");
            (Proposal::Bind { n, m }, desc)
        }
        Asked::Unbind { n, m } => {
            let desc = format!("解除 {n} 与 {m} 的绑定");
            (Proposal::Unbind { n, m }, desc)
        }
    };
    let at = crate::file_sink::now_ms();
    let text = format!("提议{desc}：{}", reason.trim());
    let id = rt
        .nmk_ledger_mut(caller.index)
        .map_err(refuse)?
        .propose(&caller.ns, proposal, &text, at)
        .map_err(ledger_error)?;
    Ok(Out {
        text: format!(
            "已提议 {id}：{desc}。它进了待确认，用户点开并确认（answer {id} --yes）后才生效"
        ),
        json: json!({"question": id, "proposal": desc}),
    })
}

/// `answer D TEXT|--yes|--no REASON` on the NS's focus ([`conclude`]). When the step was edited
/// since the question was asked, the conclusion was written into its document first: the K gets
/// both as one instruction, by a renewed snapshot, once every case has its ID.
/// Example: ("d8", Text) after a `spec edit` of c1's step -> c1's snapshot renewed, then answered.
fn answer(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    id: String,
    body: AnswerBody,
    later: &mut Option<Later>,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let written = ledger
        .questions
        .get(&id)
        .filter(|question| question.kind == QKind::Ask && matches!(body, AnswerBody::Text(_)))
        .and_then(|question| {
            let change = question.change.clone()?;
            snapshot_outdated(ledger, &change, question.at).then_some(change)
        });
    let Some(change) = written else {
        return conclude(rt, caller, &id, body, None);
    };
    let nodes = vec![ledger.changes[&change].node.clone()];
    let then = move |rt: &mut WorkspaceRuntime, caller: &Caller, numbered: &Numbered, _: &mut _| {
        conclude(rt, caller, &id, body, Some((&change, numbered)))
    };
    rt.nmk_number_cases(caller, nodes, later, Box::new(then))
}

/// Close a question: its asker is mailed, after the snapshot of `written` (its change, the
/// numbered step) is renewed; a "which M" question takes the M; a proposal runs on --yes; a stop
/// confirmation stops the M. Example: ("d3", Yes) for NewM {billing} -> "d3 已确认：新建了 m2";
/// ("d150", Text) while the focus is d155 -> refused.
fn conclude(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    id: &str,
    body: AnswerBody,
    written: Option<(&str, &Numbered)>,
) -> Handled {
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let kind = ledger
        .questions
        .get(id)
        .map(|question| question.kind.clone())
        .ok_or_else(|| refuse(format!("no question {id}")))?;
    let asker = ledger.questions[id].asker.id();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    match body {
        AnswerBody::Text(text) => {
            let seq = ledger
                .answer(&caller.ns, id, &text, at)
                .map_err(ledger_error)?;
            if let (Some((change, numbered)), Some(seq)) = (written, seq) {
                rt.nmk_record_plan_spec(caller.index, change, numbered);
                let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
                ledger.add_to_mail(
                    seq,
                    "结论已写进文档，快照已换成最新：按 `change C` 里的快照做，和这封信有出入时以文档为准。",
                );
            }
            let text = match &kind {
                QKind::Route { node, .. } => {
                    let m = text.trim();
                    let listed = hand_over(rt, caller, node, m, std::slice::from_ref(node), at)?;
                    format!(
                        "{id} 已答复：{node} 交给 {m}，文档变更已发给它{}",
                        handed_over(listed)
                    )
                }
                _ if seq.is_some() => format!("{id} 已答复，{asker} 会在信箱里读到"),
                _ => format!("{id} 已答复"),
            };
            Ok(Out {
                text,
                json: json!({"question": id, "answered": true, "mail": seq}),
            })
        }
        AnswerBody::Yes => {
            let created = ledger.confirm(&caller.ns, id, at).map_err(ledger_error)?;
            let mut text = format!("{id} 已确认");
            if let QKind::ConfirmStopM { m } = &kind {
                // The ledger marked it stopped; stopping it now makes the reply true at once.
                rt.nmk_stop_m(caller.index, m, true, "stopped by main")
                    .map_err(refuse)?;
                text.push_str(&format!("：{m} 已强行停下（连同它的 K）"));
            }
            if let Some(created) = &created {
                text.push_str(&format!("：新建了 {created}"));
            }
            Ok(Out {
                text,
                json: json!({"question": id, "confirmed": true, "created": created}),
            })
        }
        AnswerBody::No(reason) => {
            ledger
                .reject(&caller.ns, id, &reason, at)
                .map_err(ledger_error)?;
            Ok(Out {
                text: format!("{id} 已否决：什么都没改"),
                json: json!({"question": id, "rejected": true}),
            })
        }
    }
}

/// `withdraw D REASON`: the main dialogue takes back its own proposal (or any pending item of
/// its NS; its asker is told by mail). Example: ("d3", "先不拆") -> "已撤回 d3".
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

/// `assign NODE M`: the node and the nodes under it belong to M (of the caller's NS) from now
/// on, a step-level assignment overriding its task's; pending "which M" questions under it are
/// settled and their parked changes mailed, and the unfinished steps M takes over are listed
/// in one mail. Example: ("shop#p1", "m2") -> "shop#p1 和它下面的文档归 m2：…；3 个没完成的 step
/// 已发信给它".
fn assign(rt: &mut WorkspaceRuntime, caller: &Caller, node: &str, m: &str) -> Handled {
    let target = rt.nmk_spec_target(caller.index, node).map_err(refuse)?;
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let ns = ledger
        .agent_as(m, AgentRole::M)
        .map_err(ledger_error)?
        .ns
        .clone();
    if ns != caller.ns {
        return Err(refuse(format!("{m} belongs to NS {ns}")));
    }
    ledger.assign(&target.spec_id, m).map_err(ledger_error)?;
    let settled = ledger.settle_routes_under(&target.spec_id, at);
    let mailed: Vec<String> = settled
        .iter()
        .filter_map(|(id, _)| match &ledger.questions.get(id)?.kind {
            QKind::Route { node, .. } => Some(node.clone()),
            _ => None,
        })
        .collect();
    let listed = hand_over(rt, caller, &target.spec_id, m, &mailed, at)?;
    let ids: Vec<&str> = settled.iter().map(|(id, _)| id.as_str()).collect();
    let mut text = format!(
        "{} 和它下面的文档归 {m}：之后的文档变更发给 {m}",
        target.spec_id
    );
    if !ids.is_empty() {
        text.push_str(&format!(
            "；待确认 {} 一并结了，文档变更已发出",
            ids.join("、")
        ));
    }
    text.push_str(&handed_over(listed));
    Ok(Out {
        text,
        json: json!({"node": target.spec_id, "m": m, "settled": ids, "listed": listed}),
    })
}

/// One mail to M with the unfinished steps under `node` that are now its own: not ticked, not
/// owned by a more specific M, no open change of another M, and not in `mailed` (their parked
/// change just went out). Returns how many it lists; none -> no mail. An M not running starts
/// for its mail as usual. Example: assign shop#p1 m2 with a1 open, a2 ticked, a3 assigned to m1
/// -> 1, "shop#p1 归你了，下面 1 个 step 还没完成：\n- shop#p1/t1/a1「导出」\n…".
fn hand_over(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    node: &str,
    m: &str,
    mailed: &[String],
    at: u64,
) -> Result<usize, Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let steps: Vec<String> = rt.slots[caller.index]
        .nmk
        .iter()
        .flat_map(|view| &view.requirements)
        .filter(|step| step.kind == crate::data::WorkflowAgentTargetKind::Step && !step.completed)
        .filter(|step| at_or_below(&step.spec_id, node) && !mailed.contains(&step.spec_id))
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

/// The M must be of the caller's NS, e.g. ("m1" of NS main, c-main) -> Ok; m3 of NS search ->
/// Err("m3 is not an M of NS main").
fn own_m(rt: &WorkspaceRuntime, caller: &Caller, m: &str) -> Result<(), Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    match ledger.agents.get(m) {
        Some(agent) if agent.role == AgentRole::M && agent.ns == caller.ns => Ok(()),
        _ => Err(refuse(format!("{m} is not an M of NS {}", caller.ns))),
    }
}

/// `m stop M`: an M without open changes stops now with its K; with open changes the user
/// confirms first (a ConfirmStopM 待确认; `answer D --yes` forces it). Example: m1 idle ->
/// "m1 已停"; m1 with c34 open -> "… 已进待确认 d4".
fn m_stop(rt: &mut WorkspaceRuntime, caller: &Caller, m: &str) -> Handled {
    own_m(rt, caller, m)?;
    match rt
        .nmk_stop_m(caller.index, m, false, "stopped by main")
        .map_err(refuse)?
    {
        StopM::Stopped => Ok(Out {
            text: format!("{m} 已停（连同它的 K）；gsdv 不会自己再拉起它，`m start {m}` 重新启动"),
            json: json!({"m": m, "stopped": true}),
        }),
        StopM::NeedsConfirm(open) => {
            let text = format!(
                "{m} 还有在途变更 {}：停掉它会连带停掉它的 K，在途工作停在原地。确认要强行停吗？",
                open.join("、")
            );
            let at = crate::file_sink::now_ms();
            let id = rt
                .nmk_ledger_mut(caller.index)
                .map_err(refuse)?
                .ask_stop_m(m, &text, at)
                .map_err(ledger_error)?;
            Ok(Out {
                text: format!(
                    "{m} 还有在途变更 {}：已进待确认 {id}，用户点开它确认（answer {id} --yes）后才停",
                    open.join("、")
                ),
                json: json!({"m": m, "stopped": false, "question": id, "open": open}),
            })
        }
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
