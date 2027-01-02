//! The read-only commands every role runs (a K with `--as`): rules, whoami, and the counted
//! reads status, todo, changes, change, docs, questions, question, log, overview, history (each
//! in its own file below), limited per caller and K name per minute.
mod change;
mod changes;
mod doc_text;
mod docs;
mod fmt;
mod history;
mod log;
mod overview;
mod questions;
mod status;
mod todo;
mod view;

pub use doc_text::Texts;

use super::{Caller, Handled, Later, Out, refuse};
use crate::nmk_cli::Command;
use crate::nmk_ledger::{AgentRole, Finished, Ledger, Question};
use crate::workspace::nmk::read_limit::{READS_PER_WINDOW, WINDOW};
use crate::workspace::nmk::{RuntimeEvent, WorkspaceRuntime};
use serde_json::json;
use std::path::Path;

/// A read whose blocking part (the journal of `log`, the record file of `history`, the files of
/// finished work) ran on the blocking pool: its reply and outcome, back to the drain, e.g. m2's `log
/// c1` with its rows.
pub struct ReadDone {
    /// The command's open reply.
    later: Later,
    /// What the read produced.
    found: Found,
}

/// What the blocking part of a read found.
enum Found {
    /// The reply itself.
    Reply(Handled),
    /// Finished work a command shows, to be put back in place for its reply, e.g. c30 for `change c30`.
    Finished(Command, Finished),
}

impl WorkspaceRuntime {
    /// Finish a read that ran off the drain through the common reply exit. Example: m2's
    /// `log c1` -> "日志 · c1 · 最近 7 条 …\n未读 0 条（`gsdv nmk inbox`）".
    pub(in crate::workspace::nmk) fn nmk_read_done(&mut self, done: ReadDone) {
        let handled = match done.found {
            Found::Reply(handled) => handled,
            Found::Finished(command, finished) => {
                self.nmk_read_finished(&done.later, command, finished)
            }
        };
        self.nmk_finish(done.later, handled);
    }

    /// The reply of a read about finished work, from the ledger as it is now with that work back in
    /// place. Example: `change c30` with done/c30.json read -> c30 with its delivery and rounds; the
    /// file gone -> the rest of c30 and a line that names the file.
    fn nmk_read_finished(&self, later: &Later, command: Command, finished: Finished) -> Handled {
        let index = self.slot_index_by_path(later.path());
        let (Some(index), Some(caller)) = (index, later.caller()) else {
            return Err(refuse("workspace closed before completion"));
        };
        let caller = Caller {
            index,
            ..caller.clone()
        };
        let failed = finished.failed.join("；");
        let ledger = self.nmk_ledger(index).map_err(refuse)?.filled(finished);
        let view = view::View::of(self, &caller, &ledger);
        let mut out = read(&view, command)?;
        if !failed.is_empty() {
            out.text
                .push_str(&format!("\n做完的内容读不出来：{failed}"));
            out.json["unread_files"] = json!(failed);
        }
        Ok(out)
    }
}

/// The finished work a read shows in full: a change with the questions about it, one question, or all
/// questions. Example: `change c30` with c30 and its d81 moved out -> ["c30", "d81"]; `todo` -> [].
fn finished_in(ledger: &Ledger, command: &Command) -> Vec<String> {
    let questions = |of: &dyn Fn(&String, &Question) -> bool| -> Vec<String> {
        let mut all = ledger.questions.iter().filter(|(_, one)| one.in_done);
        let picked = all.by_ref().filter(|(id, one)| of(id, one));
        picked.map(|(id, _)| id.clone()).collect()
    };
    match command {
        Command::Change { change } => {
            let moved = ledger.changes.get(change).is_some_and(|one| one.in_done);
            let mut ids = questions(&|_, one| one.change.as_deref() == Some(change));
            ids.extend(moved.then(|| change.clone()));
            ids
        }
        Command::Question { id } => questions(&|one, _| one == id),
        Command::Questions { all: true, .. } => questions(&|_, _| true),
        _ => Vec::new(),
    }
}

/// Whether the command is one of these, e.g. Whoami -> true, Inbox -> false.
pub(super) fn owns(command: &Command) -> bool {
    matches!(
        command,
        Command::Rules
            | Command::Whoami
            | Command::Status { .. }
            | Command::Todo { .. }
            | Command::Changes { .. }
            | Command::Change { .. }
            | Command::Docs { .. }
            | Command::Questions { .. }
            | Command::Question { .. }
            | Command::Log { .. }
            | Command::Overview
            | Command::History { .. }
            | Command::Queue
    )
}

/// Run a read-only command for `caller`; the counted reads first pass the read limit. `log` and
/// `history`, and a read that shows finished work, take the reply and read their files on the blocking
/// pool ([`ReadDone`]).
/// Example: Whoami from m1 with `--as k13` -> Ok("你是 m1:k13 …"); the 21st `status` of
/// m1:k13 within a minute -> Err("读命令太频繁 …").
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    let counted = !matches!(command, Command::Rules | Command::Whoami);
    if counted {
        limit(rt, caller)?;
    }
    run(rt, caller, command, later)
}

/// Run a read-only command that nobody counts: [`handle`] after its limit, and a look from the web.
/// Example: `change c30` -> c30 in full.
pub(super) fn run(
    rt: &WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    match command {
        Command::Rules => Ok(rules(caller)),
        Command::Queue => super::queue::list(rt, caller.index),
        Command::Whoami => whoami(rt, caller),
        Command::Log {
            change,
            agent,
            limit,
        } => {
            let workspace = rt.slots[caller.index].data.path.clone();
            let job = log::job(&workspace, change, agent, limit)?;
            off_drain(rt, later, job)
        }
        Command::History { before } => {
            let job = history::job(rt.nmk_ledger(caller.index).map_err(refuse)?, caller, before);
            off_drain(rt, later, job)
        }
        other => {
            let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
            let ids = finished_in(ledger, &other);
            let path = rt.slots[caller.index].data.nmk_ledger.path();
            match path.filter(|_| !ids.is_empty()).map(Path::to_owned) {
                Some(path) => off_drain_found(rt, later, move || {
                    Found::Finished(other, Finished::read(&path, &ids))
                }),
                None => read(&view::View::of(rt, caller, ledger), other),
            }
        }
    }
}

/// The texts of documents, read on the blocking pool ([`doc_text`]). Example: {node: "shop#p1/t1"} ->
/// that task's own text.
pub(super) fn texts(
    rt: &WorkspaceRuntime,
    caller: &Caller,
    ask: Texts,
    later: &mut Option<Later>,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let workspace = &rt.slots[caller.index].data.path;
    let view = view::View::of(rt, caller, ledger);
    let job = doc_text::job(&view, workspace, &caller.ns, ask)?;
    off_drain(rt, later, job)
}

/// Run the blocking part of a read off the drain; its reply waits for it. Example: the job of
/// `log c1` -> [`RuntimeEvent::Read`] with its rows; the value returned here is not sent.
fn off_drain(
    rt: &WorkspaceRuntime,
    later: &mut Option<Later>,
    job: Box<dyn FnOnce() -> Handled + Send>,
) -> Handled {
    off_drain_found(rt, later, move || Found::Reply(job()))
}

/// [`off_drain`] for a part that is not the reply yet, e.g. the files of c30 for `change c30`.
fn off_drain_found(
    rt: &WorkspaceRuntime,
    later: &mut Option<Later>,
    job: impl FnOnce() -> Found + Send + 'static,
) -> Handled {
    let later = later
        .take()
        .ok_or_else(|| refuse("this reply cannot wait"))?;
    let tx = rt.app_event_tx.clone();
    let _ = crate::task::spawn_blocking_on(&rt.background_runtime, move || {
        let found = job();
        (tx)(RuntimeEvent::Read(Box::new(ReadDone { later, found })));
    });
    Ok(Out {
        text: String::new(),
        json: json!({}),
    })
}

/// One counted read over the view. Example: Change {c34} -> change::run(view, "c34").
fn read(view: &view::View, command: Command) -> Handled {
    match command {
        Command::Status { ns, all } => status::run(view, ns.as_deref(), all),
        Command::Todo { ns, all } => todo::run(view, ns.as_deref(), all),
        Command::Changes { ns, m, n, state } => changes::run(
            view,
            changes::Filter {
                ns: ns.as_deref(),
                m: m.as_deref(),
                n: n.as_deref(),
                state,
            },
        ),
        Command::Change { change } => change::run(view, &change),
        Command::Docs { node, ns, all } => docs::run(view, node.as_deref(), ns.as_deref(), all),
        Command::Questions { ns, mine, all } => questions::run(view, ns.as_deref(), mine, all),
        Command::Question { id } => questions::one(view, &id),
        Command::Overview => overview::run(view),
        other => Err(refuse(format!("`{}` is not a read", other.verb()))),
    }
}

/// Count one read of the caller (its K name apart) against the per-minute limit, or the
/// refusal that says when it may read again and what to do meanwhile. Example: m1:k13's 21st
/// read this minute -> Err("读命令太频繁：m1:k13 …约 37 秒后再读 …").
fn limit(rt: &mut WorkspaceRuntime, caller: &Caller) -> Result<(), Out> {
    let Some(nodes) = rt.slots[caller.index].nmk.as_mut() else {
        return Ok(());
    };
    let who = caller.name();
    nodes
        .reads
        .take(&who, std::time::Instant::now())
        .map_err(|wait| {
            let seconds = wait.as_secs().max(1);
            Out {
                text: format!(
                    "读命令太频繁：{who} 在 {} 秒内已读 {READS_PER_WINDOW} 次（每个调用者、每个 K 名各自计数），约 {seconds} 秒后再读。别轮询：先用已拿到的信息推进；`change C` 一次给全一个变更，`status` 给全 NS；有新信时回复末尾的「未读」会变。",
                    WINDOW.as_secs()
                ),
                json: json!({
                    "error": "read limit",
                    "caller": who,
                    "limit": READS_PER_WINDOW,
                    "window_secs": WINDOW.as_secs(),
                    "retry_after_secs": seconds,
                }),
            }
        })
}

/// `rules`: the rules every role shares and the caller's role rules (a K's with `--as`).
/// Example: m1 -> common.md + m.md; m1 `--as k13` -> common.md + k.md.
fn rules(caller: &Caller) -> Out {
    let text = match caller.k {
        Some(_) => crate::nmk_ledger::K_RULES,
        None => caller.role.rules(),
    };
    Out {
        text: text.trim_end().to_owned(),
        json: json!({ "rules": text }),
    }
}

/// `whoami`: who gsdv takes the caller for, its NS and the workspace.
/// Example: c-main -> "你是 c-main：NS Main 的主对话（角色 c）\n工作区 /w".
fn whoami(rt: &WorkspaceRuntime, caller: &Caller) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let agent = ledger
        .agents
        .get(&caller.agent)
        .ok_or_else(|| refuse(format!("{} is not in the ledger", caller.agent)))?;
    let ns = ledger.ns_label(&caller.ns);
    let label = ledger.label_of(&caller.agent);
    let (role, who) = match (&caller.k, agent.role) {
        (Some(k), _) => (
            "k",
            format!(
                "你是 {}:{k}：{} 的 subagent K，属于 NS「{ns}」",
                caller.agent, caller.agent
            ),
        ),
        (None, AgentRole::Main) => (
            "c",
            format!("你是 {}：NS「{ns}」的主对话（角色 c）", caller.agent),
        ),
        (None, role) => (
            role.as_str(),
            format!(
                "你是 {}：{}「{}」，属于 NS「{ns}」（角色 {}）",
                caller.agent,
                role.title(),
                label,
                role.as_str()
            ),
        ),
    };
    let workspace = rt.slots[caller.index].data.path.clone();
    let paused = rt.workspace_store_paused.borrow().clone();
    let mut text = format!("{who}\n工作区 {}", workspace.display());
    if let Some(reason) = &paused {
        text.push_str(&format!("\nNMK 已暂停：工作区存储写入失败（{reason}）"));
    }
    Ok(Out {
        text,
        json: json!({
            "agent": caller.agent,
            "k": caller.k,
            "name": caller.name(),
            "role": role,
            "label": label,
            "ns": caller.ns,
            "ns_label": ns,
            "workspace": workspace,
            "paused": paused,
        }),
    })
}
