//! A plain agent's `gsdv spec add-step` / `gsdv spec submit` (not an NMK role), with its spec
//! capability: add-step writes a step like an N's (no `--why`), submit hands the step to an M.
//! Without `--m` the step's owner decides, else the workspace's only M; when that is ambiguous
//! the agent is told to ask the user which M.
use super::{Handled, Later, Out, refuse};
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_cli::Command;
use crate::nmk_ledger::{AgentRole, MailKind};
use crate::nmk_socket::PlainAgent;
use crate::workspace::nmk::WorkspaceRuntime;
use crate::workspace::nmk_entry::EngineStage;
use serde_json::json;

/// Run a plain agent's spec write. Example: `add-step shop#p1/t1 --title 导出 --file f` ->
/// "已写入 shop#p1/t1/a1b2c3 …" once loaded; `submit shop#a1b2c3 修复` with m1 and m2 and no
/// owner -> refused: ask the user which M.
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    plain: PlainAgent,
    command: Command,
    json: bool,
    reply: tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
) {
    let verb = command.verb();
    let later = Later::plain(plain.workspace.clone(), &plain.agent_id, json, verb, reply);
    let index = match authorize(rt, &plain) {
        Ok(index) => index,
        Err(error) => return rt.nmk_finish(later, Err(refuse(error))),
    };
    let agent = plain.agent_id.as_str();
    match command {
        Command::PlainAddStep { task, title, body } => {
            let edit = crate::nmk_spec::Edit::AddStep { title, body };
            match rt.nmk_spec_job(index, agent, true, &task, edit, None) {
                Ok((job, meta)) => rt.nmk_spec_run(job, meta, later),
                Err(error) => rt.nmk_finish(later, Err(refuse(error))),
            }
        }
        Command::PlainSubmit { step, text, m } => {
            let handled = submit(rt, index, agent, &step, &text, m.as_deref());
            rt.nmk_finish(later, handled);
        }
        _ => rt.nmk_finish(later, Err(refuse("not a plain agent's spec write"))),
    }
}

/// The rail position of the caller's workspace, after its capability and NMK checks.
/// Example: a valid token on a workspace whose NMK runs -> Ok(0); NMK off -> Err(what to do).
fn authorize(rt: &WorkspaceRuntime, plain: &PlainAgent) -> Result<usize, String> {
    let index = rt
        .slot_index_by_path(&plain.workspace)
        .ok_or("Invalid agent capability")?;
    if plain.token != crate::workspace::nmk::spec_token(&plain.workspace, &plain.agent_id) {
        return Err("Invalid agent capability".into());
    }
    if let Some(reason) = rt.workspace_store_paused.borrow().clone() {
        return Err(format!(
            "NMK is paused: the workspace store could not be saved ({reason})"
        ));
    }
    let ready = rt.slots[index]
        .nmk
        .as_ref()
        .is_some_and(|view| view.engine() == EngineStage::Ready);
    if !ready {
        return Err(
            "NMK is not running on this workspace: ask the user to open the N:M:K view once, then retry"
                .into(),
        );
    }
    Ok(index)
}

/// Hand a step to an M: the M named, else the step's owner, else the workspace's only M; mail
/// it the step and the brief, and give the step to it when no M owned it. Example: ("a2",
/// "shop#a1b2c3", "修复", None) owned by m1 -> "已交给 m1"; unowned with m1 and m2 -> Err("…
/// 在对话里问用户交给哪个 M，再带 --m M 重试").
fn submit(
    rt: &mut WorkspaceRuntime,
    index: usize,
    agent: &str,
    step: &str,
    text: &str,
    m: Option<&str>,
) -> Handled {
    let node = rt.nmk_spec_target(index, step).map_err(refuse)?;
    if node.kind != Kind::Step {
        return Err(refuse(format!("{step} 不是 step：submit 交的是一个 step")));
    }
    // The user agreed to have it done, which needs a case like any other step.
    let (ledger, docs) = rt.nmk_ledger_and_docs(index).map_err(refuse)?;
    ledger.without_case(&node.spec_id, docs).map_err(refuse)?;
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(index).map_err(refuse)?;
    let owner = ledger.owner_of(&node.spec_id).map(str::to_owned);
    let ms: Vec<String> = ledger
        .agents
        .iter()
        .filter(|(_, agent)| agent.role == AgentRole::M)
        .map(|(id, _)| id.clone())
        .collect();
    let chosen = match (m, &owner, ms.as_slice()) {
        (Some(m), _, _) => {
            ledger
                .agent_as(m, AgentRole::M)
                .map_err(|error| refuse(error.to_string()))?;
            m.to_owned()
        }
        (None, Some(owner), _) => owner.clone(),
        (None, None, [only]) => only.clone(),
        (None, None, []) => {
            return Err(refuse(
                "这个工作区还没有 M：在对话里请用户先在主对话里新建一个 M，再重试",
            ));
        }
        (None, None, many) => {
            return Err(refuse(format!(
                "{} 没有归哪个 M，工作区有多个 M（{}）：在对话里问用户交给哪个 M，再带 `--m M` 重试",
                node.spec_id,
                many.join("、")
            )));
        }
    };
    ledger.set_active(&node.spec_id, true);
    if owner.is_none() {
        ledger
            .assign(&node.spec_id, &chosen, at)
            .map_err(|error| refuse(error.to_string()))?;
    }
    let mail = format!(
        "{agent}（普通 agent，用户已同意）交来 step {}「{}」：{}\n要开发就 `gsdv nmk start {}`。",
        node.spec_id,
        node.label.trim(),
        text.trim(),
        node.spec_id
    );
    let seq = ledger
        .append_mail(&chosen, None, MailKind::Request, &mail, at)
        .map_err(|error| refuse(error.to_string()))?;
    Ok(Out {
        text: format!("已交给 {chosen}：{} 由它安排开发", node.spec_id),
        json: json!({"m": chosen, "node": node.spec_id, "mail": seq}),
    })
}
