//! A K's commands, run inside its M with `--as kNN`: inbox, worktree, result, depend, ask,
//! withdraw, halt, and what it does on the test machines ([`super::queue`]). Every one needs the K to be declared by its M; a command about a change
//! names it with `--change C` when the K holds several, and a change of another K or another M
//! is refused naming its holder.
use super::{Caller, Handled, Later, Out, m, not_yours, queue, refuse};
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_cli::Command;
use crate::nmk_ledger::{Asker, Ledger, Mail, QKind, QuestionDraft};
use crate::workspace::nmk::WorkspaceRuntime;
use crate::workspace::nmk::hold::HoldWait;
use crate::workspace::nmk::worktree::TreeAsk;
use serde_json::json;

/// Run a K command. Example: `--as k13 worktree c34` -> c34's worktree path; `--as k13
/// declare …` -> refused (declarations are the M's).
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    let k = caller.k.clone().unwrap_or_default();
    if !matches!(
        command,
        Command::Inbox
            | Command::Worktree { .. }
            | Command::Result { .. }
            | Command::Depend { .. }
            | Command::Ask { .. }
            | Command::Withdraw { .. }
            | Command::Halt { .. }
            | Command::HandIn { .. }
            | Command::Borrow { .. }
            | Command::Extend { .. }
            | Command::GiveBack { .. }
            | Command::Borrowed { .. }
    ) {
        return Err(not_yours(&command, caller));
    }
    declared(rt, caller, &k)?;
    match command {
        Command::Inbox => inbox(rt, caller, &k),
        Command::Worktree { change } => {
            let change = k_change(rt, caller, &k, change.as_deref())?;
            let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
            // Its tree went with the end of the change; a new one would only be removed again.
            if let Some(end) = ledger.changes.get(&change).and_then(m::ended) {
                return Err(refuse(format!(
                    "{change} {end}，它的 worktree 已删除，没有要做的了；分支上的提交还在"
                )));
            }
            let Some(reply) = later.take() else {
                return Err(refuse("this reply cannot wait"));
            };
            rt.nmk_ensure_worktrees(caller.index, vec![change], reply, TreeAsk::Worktree);
            Ok(Out {
                text: String::new(),
                json: json!({}),
            })
        }
        Command::Result {
            text,
            cases,
            change,
        } => {
            let change = k_change(rt, caller, &k, change.as_deref())?;
            rt.nmk_result(caller.index, &k, &change, &text, cases, later)
        }
        Command::Depend { ids, change } => {
            let change = k_change(rt, caller, &k, change.as_deref())?;
            depend(rt, caller, &k, &change, ids)
        }
        Command::Ask {
            question,
            options,
            recommend,
            detail,
            change,
        } => {
            let change = k_change(rt, caller, &k, change.as_deref())?;
            let draft = QuestionDraft {
                asker: Asker::K {
                    m: caller.agent.clone(),
                    label: k.clone(),
                },
                kind: QKind::Ask,
                change: Some(change),
                text: question,
                options,
                recommend,
                detail,
            };
            m::ask(rt, caller, draft)
        }
        Command::HandIn { .. } => queue::hand_in(rt, caller, &k, command, later),
        Command::Borrow {
            places,
            needs,
            claims,
            minutes,
            why,
            change,
        } => {
            let change = k_change(rt, caller, &k, change.as_deref())?;
            let borrow = queue::borrowed(&k, &change, places, needs, claims, minutes, why);
            queue::wait(rt, caller, borrow, later)
        }
        Command::Extend { job, minutes } => queue::extend(rt, caller, &k, &job, minutes),
        Command::GiveBack { job } => queue::give_back(rt, caller, &k, &job),
        Command::Borrowed { places } => queue::has(rt, caller, &k, &places),
        Command::Withdraw { id, reason } => m::withdraw(rt, caller, &id, &reason),
        Command::Halt { reason } => m::halt(rt, caller, &reason),
        other => Err(not_yours(&other, caller)),
    }
}

/// Refuse a K its M declared no change for. Example: m1 `--as k99 inbox` with no declaration
/// -> Err("k99 is not declared in m1 …").
fn declared(rt: &WorkspaceRuntime, caller: &Caller, k: &str) -> Result<(), Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    if ledger.k_changes(&caller.agent, k).is_empty() {
        return Err(refuse(format!(
            "{k} is not declared in {}: the M declares it first (`gsdv nmk declare {k} C…`); `gsdv nmk declarations` lists who works on what",
            caller.agent
        )));
    }
    Ok(())
}

/// The change a K command is about: the one named (it must be the K's), or the K's only one.
/// Example: k13 holding c34 and c40 without `--change` -> Err("… name one with --change C");
/// k14 naming c34 declared to k13 -> Err("c34 is declared to m1:k13, not to k14 …"); c9 of m2
/// -> Err("c9 belongs to m2 …").
pub(super) fn k_change(
    rt: &WorkspaceRuntime,
    caller: &Caller,
    k: &str,
    wanted: Option<&str>,
) -> Result<String, Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mine = ledger.k_changes(&caller.agent, k);
    let Some(change) = wanted else {
        let mut all = mine.iter();
        return match (all.next(), all.next()) {
            (Some(one), None) => Ok((*one).to_owned()),
            _ => Err(refuse(format!(
                "you ({}) hold {}: name one with --change C",
                caller.name(),
                mine.iter().copied().collect::<Vec<_>>().join(", ")
            ))),
        };
    };
    if mine.contains(change) {
        return Ok(change.to_owned());
    }
    let record = ledger
        .changes
        .get(change)
        .ok_or_else(|| refuse(format!("no change {change}")))?;
    if record.m != caller.agent {
        return Err(refuse(format!(
            "{change} belongs to {}, not to your M {}: you ({}) cannot act on it",
            record.m,
            caller.agent,
            caller.name()
        )));
    }
    Err(refuse(match ledger.change_k(change) {
        Some(holder) => format!(
            "{change} is declared to {}:{holder}, not to {k}: run commands about it as {holder}",
            caller.agent
        ),
        None => format!(
            "{change} is declared to no K of {}: the M declares it with `declare kNN {change}`",
            caller.agent
        ),
    }))
}

/// `inbox` of a K: every unread mail on its declared changes in full (read from now on), its
/// changes with their worktrees, and its questions still waiting for the user.
/// Example: k13 with 2 on c34, c30 landed -> "#8 c34 [退回] …\n你的变更：c30（已合入）、c34
/// （<path>）".
fn inbox(rt: &mut WorkspaceRuntime, caller: &Caller, k: &str) -> Handled {
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let mail = ledger.read_inbox_k(&caller.agent, k);
    rt.nmk_archive_mail(caller.index, &caller.agent);
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mut out = inbox_out(ledger, caller, k, &mail)?;
    queue::to_inbox(rt, caller, k, &mut out);
    Ok(out)
}

/// `inbox` for a look from outside (the web): the same, nothing marked read. Example: k13 with 2 on
/// c34 -> both; k13's own `inbox` still has them.
pub(super) fn inbox_look(ledger: &Ledger, caller: &Caller, k: &str) -> Handled {
    inbox_out(ledger, caller, k, &ledger.inbox_k(&caller.agent, k))
}

/// The reply of a K's `inbox` with `mail`. Example: no mail, c34 open -> "没有新信。\n你的变更：c34（…）".
fn inbox_out(ledger: &Ledger, caller: &Caller, k: &str, mail: &[Mail]) -> Handled {
    let mut text: Vec<String> = mail.iter().map(m::mail_line).collect();
    if text.is_empty() {
        text.push("没有新信。".to_owned());
    }
    let changes: Vec<String> = ledger
        .k_changes(&caller.agent, k)
        .into_iter()
        .map(|change| {
            if let Some(end) = ledger.changes.get(change).and_then(m::ended) {
                return format!("{change}（{end}）");
            }
            match ledger.worktrees.get(change) {
                Some(tree) => format!("{change}（{}）", tree.cwd.display()),
                None => format!("{change}（还没有 worktree：`--as {k} worktree {change}`）"),
            }
        })
        .collect();
    text.push(format!("你的变更：{}", changes.join("、")));
    let me = caller.name();
    let (asked, rows) = m::pending_questions(ledger, |asker| asker.id() == me);
    if !asked.is_empty() {
        text.push(format!("还没答复的问题：\n{}", asked.join("\n")));
    }
    Ok(Out {
        text: text.join("\n"),
        json: json!({
            "mail": mail.iter().map(m::mail_json).collect::<Vec<_>>(),
            "changes": changes,
            "questions": rows,
        }),
    })
}

/// `depend [ID…]`: the K's work on its change waits until every change named lands and every
/// question named is settled; without IDs, the steps its joint acceptance waits for, else the open
/// changes of the step's unfinished prerequisites. A second `depend` adds to the same hold. When all are done gsdv puts one
/// mail on the change (its M sees one wake line). Example: k13 on c8 `depend c7 d3` -> "c8 的
/// 工作在等 c7、d3 …".
fn depend(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    k: &str,
    change: &str,
    ids: Vec<String>,
) -> Handled {
    let ids = if ids.is_empty() {
        if let Some(waits) = rt.nmk_hold_joint(caller.index, change) {
            let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
            let left = ledger
                .changes
                .get(change)
                .and_then(|one| one.joint_wait.as_ref());
            let left = left.map(|wait| wait.left.clone());
            return Ok(Out {
                text: format!("{waits}。"),
                json: json!({"change": change, "held": k, "waits_for": left}),
            });
        }
        prerequisite_changes(rt, caller, change)?
    } else {
        ids
    };
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    ledger.refuse_settled(change).map_err(refuse)?;
    let targets = rt
        .nmk_wait_targets(caller.index, change, &ids)
        .map_err(refuse)?;
    rt.nmk_hold_waiting(
        caller.index,
        change,
        BlockedAction::Work,
        "",
        HoldWait::Add(targets),
    );
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let waits: Vec<String> = ledger
        .changes
        .get(change)
        .and_then(|record| record.blocks.held(&BlockedAction::Work))
        .map(|block| block.waits_for.iter().map(|w| w.id().to_owned()).collect())
        .unwrap_or_default();
    Ok(Out {
        text: format!(
            "{change} 的工作在等 {}：都完成后 gsdv 在 {change} 上给你一封信（M 看到一行叫醒）。先做不依赖它的部分；没别的可做就告诉 M 后停下。后来不用等了，告诉 M 撤掉（`continue {change}`）。",
            waits.join("、")
        ),
        json: json!({"change": change, "held": k, "waits_for": waits}),
    })
}

/// The open changes of the unfinished prerequisites (`前置`) of a change's step: what `depend`
/// without IDs waits for. Example: c12 on a step after part pkg#a1b2, c6 developing a step of
/// it -> ["c6"]; no 前置 -> Err.
fn prerequisite_changes(
    rt: &WorkspaceRuntime,
    caller: &Caller,
    change: &str,
) -> Result<Vec<String>, Out> {
    let none = || {
        refuse(
            "your step has no unfinished prerequisite: name what you wait for, e.g. `depend c7 d3`",
        )
    };
    let parts = rt.nmk_prerequisites(caller.index, change);
    if parts.is_empty() {
        return Err(none());
    }
    let uncovered: Vec<&str> = parts
        .iter()
        .filter(|(_, open)| open.is_empty())
        .map(|(part, _)| part.as_str())
        .collect();
    if !uncovered.is_empty() {
        return Err(refuse(format!(
            "prerequisite {} has no open change to wait for yet: tell your M",
            uncovered.join(", ")
        )));
    }
    Ok(parts.into_iter().flat_map(|(_, open)| open).collect())
}
