//! M's own commands: inbox, start, declare, declarations, ask, withdraw, accept, return,
//! block, continue, halt. `ask`, `withdraw`, `halt` and the inbox's question list are
//! shared with the M's K (k.rs).
use super::{Caller, Handled, Later, Out, not_yours, refuse};
use crate::nmk_block::{BlockedAction, WaitTarget};
use crate::nmk_cli::Command;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{
    Asker, Change, EnvironmentPause, Ledger, Mail, MailKind, QKind, QuestionDraft,
};
use crate::workspace::nmk::WorkspaceRuntime;
use crate::workspace::nmk::hold::HoldWait;
use crate::workspace::nmk::plan_spec::snapshot_outdated;
use crate::workspace::nmk::worktree::TreeAsk;
use serde_json::{Value, json};

/// Run an M command (without `--as`); `later` is the reply, taken by a command that waits
/// for background work. Example: `declare k13 c34` -> c34's worktree path once it is there;
/// `spec edit …` -> refused (documents are N's and the main dialogue's).
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    match command {
        Command::Inbox => inbox(rt, caller),
        Command::Start { node } => start(rt, caller, &node),
        Command::Declare { k, changes } => declare(rt, caller, &k, changes, later),
        Command::Declarations => declarations(rt, caller),
        Command::Ask {
            question,
            options,
            recommend,
            detail,
            change,
        } => {
            let draft = QuestionDraft {
                asker: Asker::M {
                    id: caller.agent.clone(),
                },
                kind: QKind::Ask,
                change,
                text: question,
                options,
                recommend,
                detail,
            };
            ask(rt, caller, draft)
        }
        Command::Withdraw { id, reason } => withdraw(rt, caller, &id, &reason),
        Command::Accept { change, round } => verdict(rt, caller, &change, round, None),
        Command::Return {
            change,
            round,
            feedback,
        } => verdict(rt, caller, &change, round, Some(&feedback)),
        Command::Block {
            change,
            reason,
            waits,
        } => block(rt, caller, &change, Some(&reason), &waits),
        Command::BlockHold { change, waits } => block(rt, caller, &change, None, &waits),
        Command::Continue { change } => resume(rt, caller, &change),
        Command::Halt { reason } => halt(rt, caller, &reason),
        other => Err(not_yours(&other, caller)),
    }
}

/// A change of the calling M, open for work. Example: ("c34", m1) -> Ok; c34 of m2 ->
/// Err("c34 belongs to m2"); landed -> Err.
fn own_change<'a>(ledger: &'a Ledger, caller: &Caller, change: &str) -> Result<&'a Change, Out> {
    let record = ledger
        .changes
        .get(change)
        .ok_or_else(|| refuse(format!("no change {change}")))?;
    if record.m != caller.agent {
        return Err(refuse(format!(
            "{change} belongs to {}, not to {}",
            record.m, caller.agent
        )));
    }
    if !record.is_open() {
        return Err(refuse(format!("{change} has landed or was cancelled")));
    }
    Ok(record)
}

/// How a closed change ended, e.g. landed -> Some("已合入"), cancelled -> Some("已取消"), open ->
/// None.
pub(super) fn ended(change: &Change) -> Option<&'static str> {
    if change.landed_at.is_some() {
        Some("已合入")
    } else {
        change.cancelled.is_some().then_some("已取消")
    }
}

/// The mail kind in the inbox's words, e.g. DependencyMet -> "等待结束".
pub(super) fn kind_label(kind: MailKind) -> &'static str {
    match kind {
        MailKind::DocChange => "文档变更",
        MailKind::Assigned => "接手",
        MailKind::Request => "请求",
        MailKind::Answer => "答复",
        MailKind::Withdrawn => "撤回",
        MailKind::Conflict => "冲突",
        MailKind::Resume => "恢复",
        MailKind::VerifyFailed => "验证失败",
        MailKind::DependencyMet => "等待结束",
        MailKind::Returned => "退回",
        MailKind::Landed => "已合入",
        MailKind::Review => "看 diff",
        MailKind::LandHeld => "合入受阻",
        MailKind::Cancelled => "已取消",
        MailKind::Amended => "改了 case",
        MailKind::TargetRewritten => "目标分支改写",
    }
}

/// One mail in full for an inbox, e.g. "#7 [文档变更] n1 changed …"; on a change: "#8 c34
/// [退回] …".
pub(super) fn mail_line(mail: &Mail) -> String {
    let on = mail
        .change
        .as_deref()
        .map(|change| format!(" {change}"))
        .unwrap_or_default();
    format!(
        "#{}{on} [{}] {}",
        mail.seq,
        kind_label(mail.kind),
        mail.text
    )
}

/// A mail as JSON, e.g. {"seq":7,"kind":"doc_change","change":null,"text":"…"}.
pub(super) fn mail_json(mail: &Mail) -> Value {
    json!({"seq": mail.seq, "kind": mail.kind, "change": mail.change, "text": mail.text})
}

/// The pending questions `keep` selects by asker, as lines and JSON: what the asker asked and
/// has no answer for yet, also after a restart. Example: m1 -> ["d3（m1）要不要拆？"].
pub(super) fn pending_questions(
    ledger: &Ledger,
    keep: impl Fn(&Asker) -> bool,
) -> (Vec<String>, Vec<Value>) {
    let mut lines = Vec::new();
    let mut rows = Vec::new();
    for (id, question) in ledger.pending(None) {
        if !keep(&question.asker) {
            continue;
        }
        let on = question
            .change
            .as_deref()
            .map(|change| format!(" · {change}"))
            .unwrap_or_default();
        lines.push(format!(
            "{id}（{}{on}）{}",
            question.asker.id(),
            question.text
        ));
        rows.push(
            json!({"id": id, "asker": question.asker.id(), "change": question.change,
            "text": question.text}),
        );
    }
    (lines, rows)
}

/// `inbox`: the M's own new mail in full, one wake line per K and change with new mail, and
/// the questions of the M and its K still waiting for the user. Reading marks the mail read.
/// Example: n1 changed s1, c34 (k13) was returned, c30 (k12) landed -> "#7 [文档变更] …\n
/// c30（k12）已合入，不用叫醒 k12\n叫醒 k13：c34 未读 1 条 [退回]…".
fn inbox(rt: &mut WorkspaceRuntime, caller: &Caller) -> Handled {
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let read = ledger.read_inbox_m(&caller.agent);
    rt.nmk_archive_mail(caller.index, &caller.agent);
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mut text = Vec::new();
    for mail in &read.mail {
        text.push(mail_line(mail));
    }
    for wake in &read.wake {
        let kinds: String = wake
            .kinds
            .iter()
            .map(|kind| format!("[{}]", kind_label(*kind)))
            .collect();
        text.push(if wake.kinds == [MailKind::Landed] {
            format!("{}（{}）已合入，不用叫醒 {}", wake.change, wake.k, wake.k)
        } else {
            // The K works by its snapshot; for an edit it does not have yet, a `declare` of its
            // whole list renews it.
            let renew = if snapshot_outdated(ledger, &wake.change, 0) {
                let open: Vec<&str> = ledger
                    .k_changes(&caller.agent, &wake.k)
                    .into_iter()
                    .filter(|change| ledger.changes.get(*change).is_some_and(Change::is_open))
                    .collect();
                format!(
                    "；要它跟着新文档改，先 `declare {} {}` 换成最新快照",
                    wake.k,
                    open.join(" ")
                )
            } else {
                String::new()
            };
            format!(
                "叫醒 {}：{} 未读 {} 条 {kinds}（让它 `--as {} inbox`{renew}）",
                wake.k, wake.change, wake.unread, wake.k
            )
        });
    }
    if text.is_empty() {
        text.push("没有新信。".to_owned());
    }
    let (asked, rows) = pending_questions(ledger, |asker| asker.m() == Some(&caller.agent));
    if !asked.is_empty() {
        text.push(format!("还没答复的问题：\n{}", asked.join("\n")));
    }
    Ok(Out {
        text: text.join("\n"),
        json: json!({
            "mail": read.mail.iter().map(mail_json).collect::<Vec<_>>(),
            "wake": read.wake.iter().map(|wake| json!({"k": wake.k, "change": wake.change,
                "unread": wake.unread, "kinds": wake.kinds})).collect::<Vec<_>>(),
            "questions": rows,
        }),
    })
}

/// `start NODE`: open a development change for a step this M owns (or no M owns yet); a step
/// with an open development change is reported, not opened twice.
/// Example: m1 `start shop#p1/t1/a1b2c3` -> "开了 c35（分支 nmk/main/c35）…".
fn start(rt: &mut WorkspaceRuntime, caller: &Caller, node: &str) -> Handled {
    let step = rt
        .nmk_spec_node(caller.index, node)
        .filter(|row| row.kind == crate::data::WorkflowAgentTargetKind::Step)
        .map(|row| row.label.clone())
        .ok_or_else(|| {
            refuse(format!(
                "{node} is not a step of the loaded documents (`gsdv nmk docs` lists them)"
            ))
        })?;
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    if let Some(owner) = ledger.owner_of(node)
        && owner != caller.agent
    {
        return Err(refuse(format!(
            "{node} belongs to {owner}, not to {}",
            caller.agent
        )));
    }
    if let Some((id, change)) = ledger
        .changes
        .iter()
        .find(|(_, change)| change.node == node && change.is_open())
    {
        return Ok(Out {
            text: format!(
                "{node} 已经有在途变更 {id}（{}，分支 {}）；文档变更信挂在它上面",
                change.m, change.branch
            ),
            json: json!({"change": id, "m": change.m, "branch": change.branch, "existing": true}),
        });
    }
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let id = ledger
        .open_change(&caller.agent, node, &step, at)
        .map_err(|error| refuse(error.to_string()))?;
    let branch = ledger.changes[&id].branch.clone();
    Ok(Out {
        text: format!(
            "开了 {id}（{node}，分支 {branch}）。`declare kNN {id}` 交给一个 K，gsdv 给出它的 worktree"
        ),
        json: json!({"change": id, "node": node, "branch": branch, "existing": false}),
    })
}

/// `declare kNN C…` / `declare kNN --none`: what a K works on. A change moving from another
/// K takes what that K delivered with it; each declared change gets its plan's document
/// snapshot and its worktree (returned or rebuilt), and the reply lists the paths.
/// Example: `declare k13 c34` -> "k13 声明了：\nc34：<path>（新建），分支 nmk/main/c34".
fn declare(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    k: &str,
    changes: Vec<String>,
    later: &mut Option<Later>,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let moved: Vec<(String, String)> = changes
        .iter()
        .filter_map(|change| {
            let from = ledger.change_k(change)?;
            (from != k).then(|| (change.clone(), from.to_owned()))
        })
        .collect();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let refs: Vec<&str> = changes.iter().map(String::as_str).collect();
    ledger
        .declare(&caller.agent, k, &refs)
        .map_err(|error| refuse(error.to_string()))?;
    for (change, from) in &moved {
        ledger.reassign_k(change, from, k);
    }
    if changes.is_empty() {
        return Ok(Out {
            text: format!("{k} 不再声明任何变更"),
            json: json!({"k": k, "worktrees": []}),
        });
    }
    for change in &changes {
        rt.nmk_record_plan_spec(caller.index, change);
    }
    let Some(reply) = later.take() else {
        return Err(refuse("this reply cannot wait"));
    };
    rt.nmk_ensure_worktrees(caller.index, changes, reply, TreeAsk::Declare(k.to_owned()));
    Ok(Out {
        text: String::new(),
        json: json!({}),
    })
}

/// `declarations`: each K of this M and its changes with their worktrees.
/// Example: "k13：c30（已合入）、c34（<path>）、c40（还没有 worktree）".
fn declarations(rt: &mut WorkspaceRuntime, caller: &Caller) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mut lines = Vec::new();
    let mut rows = serde_json::Map::new();
    for (k, changes) in ledger.declarations_of(&caller.agent).into_iter().flatten() {
        let mut parts = Vec::new();
        let mut items = Vec::new();
        for change in changes {
            let tree = ledger.worktrees.get(change).map(|tree| tree.cwd.clone());
            if let Some(end) = ledger.changes.get(change).and_then(ended) {
                parts.push(format!("{change}（{end}）"));
                items.push(json!({"change": change, "ended": end}));
                continue;
            }
            parts.push(match &tree {
                Some(path) => format!("{change}（{}）", path.display()),
                None => format!("{change}（还没有 worktree）"),
            });
            items.push(json!({"change": change, "worktree": tree}));
        }
        lines.push(format!("{k}：{}", parts.join("、")));
        rows.insert(k.clone(), Value::Array(items));
    }
    if lines.is_empty() {
        lines.push(format!("{} 没有声明任何 K", caller.agent));
    }
    Ok(Out {
        text: lines.join("\n"),
        json: json!({ "declarations": rows }),
    })
}

/// `ask` of an M or a K: a question straight into the user's 待确认.
/// Example: k13 on c34 "要 Excel 吗？" -> "d7 进了用户的待确认…".
pub(super) fn ask(rt: &mut WorkspaceRuntime, caller: &Caller, draft: QuestionDraft) -> Handled {
    if draft
        .recommend
        .as_ref()
        .is_some_and(|recommend| !draft.options.contains(recommend))
    {
        return Err(refuse("--recommend must be one of the --option values"));
    }
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    let id = ledger
        .ask(draft, at)
        .map_err(|error| refuse(error.to_string()))?;
    Ok(Out {
        text: format!("{id} 进了用户的待确认。先做不依赖答复的部分；答复会作为信回来（`inbox`）。"),
        json: json!({ "question": id }),
    })
}

/// `withdraw D REASON` of an M or a K: its own question no longer needs an answer.
/// Example: k13 `withdraw d7 已解决` -> "d7 已撤回"; someone else's -> refused.
pub(super) fn withdraw(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    id: &str,
    reason: &str,
) -> Handled {
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    ledger
        .withdraw(id, &caller.name(), reason, at)
        .map_err(|error| refuse(error.to_string()))?;
    Ok(Out {
        text: format!("{id} 已撤回"),
        json: json!({ "withdrawn": id }),
    })
}

/// `halt REASON` of an M or a K: a fault that stops the whole workspace (disk full, broken
/// toolchain); the lanes and `--cmd` runs stop until the pause is lifted.
/// Example: m1:k13 `halt "磁盘满"` -> "NMK 已暂停：磁盘满".
pub(super) fn halt(rt: &mut WorkspaceRuntime, caller: &Caller, reason: &str) -> Handled {
    let path = rt.slots[caller.index].data.path.clone();
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
    if let Some(pause) = &ledger.environment_pause {
        return Ok(Out {
            text: format!("NMK 已经暂停（{}：{}）", pause.reported_by, pause.reason),
            json: json!({"paused": pause.reason, "by": pause.reported_by, "new": false}),
        });
    }
    ledger.environment_pause = Some(EnvironmentPause {
        reported_by: caller.name(),
        reason: reason.to_owned(),
        at,
        stopped: Vec::new(),
    });
    nmk_journal::record(
        &path,
        NmkEvent::Halt,
        json!({"by": caller.name(), "reason": reason}),
    );
    Ok(Out {
        text: format!("NMK 已暂停：{reason}。合入和 --cmd 停下，等用户处理后恢复。"),
        json: json!({"paused": reason, "by": caller.name(), "new": true}),
    })
}

/// `accept C ROUND` / `return C ROUND FEEDBACK`: the M's verdict on a round it reads the diff
/// of. Example: m1 `accept c25 1` -> landing; a round gsdv decides itself -> refused.
fn verdict(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    change: &str,
    round: u64,
    feedback: Option<&str>,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let record = own_change(ledger, caller, change)?;
    let review = record
        .pending_review()
        .filter(|review| review.round == round)
        .ok_or_else(|| {
            refuse(format!(
                "{change} round {round} is not waiting for a verdict"
            ))
        })?;
    if review.manager_review.is_none() {
        return Err(refuse(format!(
            "{change} round {round} is not yours to decide: you accept or return only the rounds gsdv hands you to read the diff"
        )));
    }
    rt.nmk_verdict(caller.index, change, round, feedback)
        .map_err(refuse)?;
    Ok(match feedback {
        None => Out {
            text: format!("{change} 第 {round} 轮已验收，进入合入队列；合入后信挂在 {change} 上"),
            json: json!({"change": change, "round": round, "accepted": true}),
        },
        Some(_) => Out {
            text: match rt
                .nmk_ledger(caller.index)
                .map_err(refuse)?
                .change_k(change)
            {
                Some(k) => format!(
                    "{change} 第 {round} 轮已退回，原因作为信挂在 {change} 上：叫醒 {k}，让它 `--as {k} inbox`"
                ),
                None => format!(
                    "{change} 第 {round} 轮已退回，原因作为信挂在 {change} 上：`declare` 一个 K 接手"
                ),
            },
            json: json!({"change": change, "round": round, "accepted": false}),
        },
    })
}

/// `block C REASON --wait ID…` holds the work on a change (its K's, or the M's own while no
/// K is declared) until every ID is done; `block C --hold land --wait ID…` holds its landing.
/// Both are released by gsdv once everything is done. Example: m1 `block c12 等接口 --wait c3`
/// -> "c12 的工作等 c3"; `block c12 --hold land --wait c2` -> "c12 的合入等 c2".
fn block(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    change: &str,
    reason: Option<&str>,
    waits: &[String],
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    own_change(ledger, caller, change)?;
    let targets = ledger.wait_targets(change, waits).map_err(refuse)?;
    let ids: Vec<&str> = targets.iter().map(WaitTarget::id).collect();
    let ids = ids.join("、");
    let (action, what, reason) = match reason {
        Some(reason) => {
            let agent = ledger
                .change_k(change)
                .map_or_else(|| caller.agent.clone(), str::to_owned);
            (
                BlockedAction::Work {
                    agent: agent.clone(),
                },
                format!("{agent} 的工作"),
                reason.to_owned(),
            )
        }
        None => (BlockedAction::Land, "合入".to_owned(), format!("等 {ids}")),
    };
    rt.nmk_hold_waiting(
        caller.index,
        change,
        action,
        &reason,
        HoldWait::Set(targets),
    );
    Ok(Out {
        text: format!("{change} 的{what}等 {ids}：都完成后 gsdv 自动放行，信挂在 {change} 上"),
        json: json!({"change": change, "waits_for": waits, "action": what}),
    })
}

/// `continue C`: redo once what gsdv held on the change (a refused landing, a failed
/// worktree). Example: c84's landing held by uncommitted edits -> tried again.
fn resume(rt: &mut WorkspaceRuntime, caller: &Caller, change: &str) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    own_change(ledger, caller, change)?;
    let continued = rt.nmk_continue(caller.index, change).map_err(refuse)?;
    Ok(Out {
        text: format!("{change} 继续：{}", continued.join("；")),
        json: json!({"change": change, "continued": continued}),
    })
}
