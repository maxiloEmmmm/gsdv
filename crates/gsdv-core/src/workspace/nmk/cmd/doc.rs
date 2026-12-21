//! The document commands the main dialogue and N share: spec writes (`edit`, `add-step`,
//! `add-task`, `add-project`, `init`, `drop`), `fact`, `branch`, `amend`, `cancel` and
//! `submit smoke|research`. A spec write answers once the load that has its commit is in, and
//! its changed nodes go to their M then (the work trigger); `submit` asks an M for a smoke or
//! research. Nothing here raises a 待确认 for an N.
use super::{Caller, Handled, Later, Out, refuse};
use crate::nmk_cli::Command;
use crate::nmk_ledger::LedgerError;
use crate::nmk_spec::Edit;
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;

/// Whether the command is one of these, e.g. SpecDrop -> true, Propose -> false.
pub(super) fn owns(command: &Command) -> bool {
    matches!(
        command,
        Command::SpecEdit { .. }
            | Command::SpecAddStep { .. }
            | Command::SpecAddTask { .. }
            | Command::SpecAddProject { .. }
            | Command::SpecInit { .. }
            | Command::SpecDrop { .. }
            | Command::Fact { .. }
            | Command::Branch { .. }
            | Command::Amend { .. }
            | Command::Cancel { .. }
            | Command::Submit { .. }
            | Command::Accept { .. }
            | Command::Return { .. }
    )
}

/// Run a document command of a main dialogue or an N; the reply goes to `later` now or
/// once the command finished off the drain. Example: n1's `spec add-step shop#p1/t1 …` ->
/// "已写入 shop#p1/t1/a1b2c3 …\n文档变更 shop#p1/t1/a1b2c3 → m1".
pub(super) fn handle(rt: &mut WorkspaceRuntime, caller: &Caller, command: Command, later: Later) {
    let spec = |target: String, edit: Edit, why: Option<String>| (target, edit, why);
    let write = match command {
        Command::SpecEdit {
            node,
            old,
            new,
            why,
        } => spec(node, Edit::Replace { old, new }, why),
        Command::SpecAddStep {
            task,
            title,
            body,
            why,
            coord: None,
        } => spec(task, Edit::AddStep { title, body }, why),
        Command::SpecAddStep {
            task,
            title,
            body,
            why,
            coord: Some(see),
        } => {
            let edit = Edit::Scaffold {
                title,
                body,
                see,
                cite: String::new(),
                name: String::new(),
            };
            spec(task, edit, why)
        }
        Command::SpecAddTask {
            project,
            name,
            body,
            why,
        } => spec(project, Edit::AddTask { name, body }, why),
        Command::SpecAddProject {
            repo,
            name,
            body,
            why,
        } => spec(repo, Edit::AddProject { name, body }, why),
        Command::SpecInit { repo, body, why } => spec(repo, Edit::Init { body }, why),
        Command::SpecDrop { node, why } => spec(node, Edit::Drop, why),
        Command::Fact { text, scope } => {
            // The fact itself is the feed's reason, cut to a `--why`'s length.
            let why: String = format!("常设事实：{}", text.trim())
                .chars()
                .take(crate::nmk_doc_change::WHY_CHARS)
                .collect();
            spec(scope, Edit::Fact { line: text }, Some(why))
        }
        Command::Branch {
            node,
            branch,
            unset,
            from,
        } => {
            return rt.nmk_branch(
                caller,
                node.as_deref(),
                branch.as_deref(),
                unset,
                from.as_deref(),
                later,
            );
        }
        Command::Amend {
            change,
            text,
            invalidates,
        } => return rt.nmk_amend(caller, &change, &text, &invalidates, later),
        Command::Cancel { change, reason } => {
            let handled = rt.nmk_cancel(caller, &change, &reason);
            return rt.nmk_finish(later, handled);
        }
        Command::Submit {
            kind,
            node,
            text,
            m,
        } => {
            let handled = submit(rt, caller, kind, &node, &text, m.as_deref());
            return rt.nmk_finish(later, handled);
        }
        Command::Accept { change, round } => {
            let handled = verdict(rt, caller, &change, round, None);
            return rt.nmk_finish(later, handled);
        }
        Command::Return {
            change,
            round,
            feedback,
        } => {
            let handled = verdict(rt, caller, &change, round, Some(&feedback));
            return rt.nmk_finish(later, handled);
        }
        other => {
            let out = refuse(format!("`{}` is not a document command", other.verb()));
            return rt.nmk_finish(later, Err(out));
        }
    };
    let (target, edit, why) = write;
    match rt.nmk_spec_job(
        caller.index,
        &caller.agent,
        false,
        &target,
        edit,
        why.as_deref(),
    ) {
        Ok((job, meta)) => rt.nmk_spec_run(job, meta, later),
        Err(error) => rt.nmk_finish(later, Err(refuse(error))),
    }
}

/// `submit smoke|research NODE TEXT [--m M]`: a change for the M named (an N must be bound to
/// it, a main dialogue shares its NS) or else the node's M, mailed on the change. Without an M
/// it is refused with what to do (an N raises no 待确认). Example: (n1, Smoke, "shop#p1",
/// "跑一遍导出", None) with n1 -> m1 -> "已请 m1 做 smoke：c5"; no M -> refused.
fn submit(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    kind: crate::nmk_model::NmkTaskKind,
    node: &str,
    text: &str,
    m: Option<&str>,
) -> Handled {
    let target = rt.nmk_spec_target(caller.index, node).map_err(refuse)?;
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let change = ledger
        .request(&caller.agent, &target.spec_id, kind, text, m, at)
        .map_err(|error| match error {
            LedgerError::NoOwner(_) => refuse(format!(
                "没有 M 负责 {}：加 `--m M` 指定，或请主对话 `assign {} M`",
                target.spec_id, target.spec_id
            )),
            LedgerError::Ambiguous { ms, .. } => refuse(format!(
                "{} 没有指定的 M，你绑定了多个 M（{}）：加 `--m M` 指定",
                target.spec_id,
                ms.join("、")
            )),
            other => refuse(other.to_string()),
        })?;
    let m = ledger.changes[&change].m.clone();
    Ok(Out {
        text: format!(
            "已请 {m} 做 {kind}：{change}（{}）。结果存在 gsdv 里，用 `gsdv nmk change {change}` 查",
            target.spec_id
        ),
        json: json!({"change": change, "m": m, "kind": kind, "node": target.spec_id}),
    })
}

/// `accept C ROUND` / `return C ROUND FEEDBACK` on a round of the caller's own smoke or
/// research (the requester decides it). Example: (n1, "c5", 1, None) on n1's smoke -> "c5 第 1
/// 轮已验收"; a change n1 did not request -> refused.
fn verdict(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    change: &str,
    round: u64,
    feedback: Option<&str>,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let record = ledger
        .changes
        .get(change)
        .ok_or_else(|| refuse(format!("no change {change}")))?;
    if record.source != caller.agent {
        return Err(refuse(format!(
            "{change} was requested by {}; you accept or return only your own smoke / research",
            record.source
        )));
    }
    let pending = record
        .pending_review()
        .is_some_and(|review| review.round == round && review.manager_review.is_none());
    if !pending {
        return Err(refuse(format!(
            "{change} round {round} is not waiting for your verdict"
        )));
    }
    rt.nmk_verdict(caller.index, change, round, feedback)
        .map_err(refuse)?;
    Ok(match feedback {
        None => Out {
            text: format!("{change} 第 {round} 轮已验收"),
            json: json!({"change": change, "round": round, "accepted": true}),
        },
        Some(_) => Out {
            text: format!("{change} 第 {round} 轮已退回，原因作为信挂在 {change} 上"),
            json: json!({"change": change, "round": round, "accepted": false}),
        },
    })
}
