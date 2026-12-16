//! `gsdv nmk cancel CHANGE REASON` in the runtime: after the ledger put the change into its
//! terminal state ([`crate::nmk_cancel::apply`]), everything tied to it follows through the
//! paths that already own each piece: the K working on it is told to stop and moves on to its
//! next queued assignment (or its tree is released through the remove path), its decisions'
//! withdrawals reach their Ns and release their waiters, every wait on the change counts as
//! done with 「cN 已取消」, drafts about it leave every N's list, the trial trees drop its
//! delivery, and M gets one note listing it all. No git ref is deleted.
use super::*;
use crate::nmk_block::WaitTarget;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::{MailEntry, Question};
use crate::nmk_model::{NmkDecisionKind, NmkState};
use crate::nmk_socket::Reply;
use serde_json::json;

/// The items outside `change_id` that wait for any of `targets` (holds on other changes, an
/// N's decisions), as labels for M's note. Example: k5 on c24 and d9 wait for c22 ->
/// ["c24 k5", "d9"]; c12's Suite hold -> ["c12 Suite"].
fn waiters(state: &NmkState, change_id: &str, targets: &[WaitTarget]) -> Vec<String> {
    use crate::nmk_block::BlockedAction;
    let waits = |list: &[WaitTarget]| list.iter().any(|target| targets.contains(target));
    let holds = state
        .blocks()
        .filter(|(id, _, block)| *id != change_id && waits(&block.waits_for))
        .map(|(id, _, block)| match &block.action {
            BlockedAction::Work { agent } => format!("{id} {agent}"),
            BlockedAction::Ready { agent } => format!("{id} {agent} 就绪"),
            BlockedAction::Land => format!("{id} 合入"),
            BlockedAction::Suite => format!("{id} Suite"),
            BlockedAction::Route { .. } => format!("{id} 等意图"),
        });
    let decisions = state
        .decisions
        .iter()
        .filter(|(_, decision)| decision.pending() && waits(&decision.waits_for))
        .map(|(id, _)| id.clone());
    holds.chain(decisions).collect()
}

impl WorkspaceRuntime {
    /// The change's source N cancels it (attended; an unattended N's cancel is a draft that
    /// `done` runs here). Refused for anyone else, a landed or cancelled change, or a landing
    /// being squashed right now.
    /// Example: n-a cancels c22 while k3 works on it and c23 waits in k3's queue -> k3 hears
    /// "c22 已取消：…，停止这项工作" and gets c23; d5 withdrawn; k5's `depend c22` released with
    /// 「c22 已取消：…」; m1 gets one [NMK cancel] note -> {"change_id":"c22","cancelled":{…},…}.
    pub(super) fn nmk_cancel(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        reason: &str,
    ) -> Reply {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        crate::nmk_cancel::check(state, actor, change_id, reason)?;
        let change = &state.changes[change_id];
        // The lane owns a squash in flight; it lands or is held, then the cancel may follow.
        let squashing = state.landing(change_id)
            && change.base.as_ref().is_some_and(|lane| {
                self.nmk_view(&path)
                    .is_some_and(|view| view.merging.contains(lane))
            });
        if squashing {
            return Err(format!(
                "{change_id} is being squashed into its target branch right now; try again in a moment (once it has landed it cannot be cancelled)"
            ));
        }
        let manager = change.manager.clone();
        let what = crate::nmk_draft::first_line(&change.text).to_owned();
        let reason = reason.trim().to_owned();
        // The outcome every waiter reads, e.g. "c22 已取消：不做了".
        let why = format!(
            "{}：{reason}",
            crate::nmk_cancel::withdrawal_reason(change_id)
        );
        // Who waits for the change or one of its decisions, before the waits are released.
        let mut targets = vec![WaitTarget::Change(change_id.to_owned())];
        targets.extend(
            state
                .decisions
                .iter()
                .filter(|(_, decision)| decision.change_id == change_id && decision.pending())
                .map(|(id, _)| WaitTarget::Decision(id.clone())),
        );
        let released = waiters(state, change_id, &targets);
        // Ks whose tree holds the change, besides those working on it.
        let trees: Vec<String> = state
            .worktrees
            .iter()
            .filter(|(_, tree)| tree.change.as_deref() == Some(change_id))
            .map(|(worker, _)| worker.clone())
            .collect();
        let now = crate::file_sink::now_ms();
        let dropped = crate::nmk_cancel::apply(
            &mut self.slots[index].data.nmk,
            change_id,
            &reason,
            actor,
            now,
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        let drafts = self.nmk_drop_change_drafts(index, change_id);
        let workers = self.nmk_cancel_workers(index, change_id, &reason, &dropped.working, &trees);
        // Every wait on the change is done, with the cancellation as its outcome; first, so a
        // hold that waited for the change reads that rather than a withdrawal of its decision.
        self.nmk_release_cancelled(index, change_id, &why);
        // Its decisions' withdrawals reach their Ns and release whatever waited for them.
        for id in &dropped.withdrawn {
            let decision = &self.slots[index].data.nmk.decisions[id];
            if decision.kind != NmkDecisionKind::LocalQuestion {
                let to = decision.source_n.clone();
                self.nmk_notify(
                    index,
                    &to,
                    None,
                    MailEntry::new(
                        None,
                        format!("decision {id} withdrawn: {why}. It no longer needs an answer."),
                    )
                    .about(Question::Withdrawn(id.clone())),
                );
            }
            self.nmk_release_decision_waiters(index, id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::ChangeCancelled,
            json!({"change": change_id, "by": actor, "reason": reason, "working": dropped.working,
                "workers": workers, "withdrawn": dropped.withdrawn, "released": released,
                "review": dropped.review, "landing": dropped.landing, "suite": dropped.suite,
                "holds": dropped.holds, "awaited": dropped.awaited, "drafts": drafts}),
        );
        // The trial trees drop its delivery; a freed slot may go to a queued K.
        self.nmk_run_merge(index);
        self.nmk_drain_worktree_queue(index);
        self.nmk_prepare_soon(index);
        let note = cancel_note(
            change_id, &what, actor, &reason, &dropped, &workers, &released, &drafts,
        );
        // A change cancelled while it waited for its intent never had an M to tell.
        if !manager.is_empty() {
            self.nmk_notify(index, &manager, None, MailEntry::new(None, note));
        }
        let cancelled = self.slots[index].data.nmk.changes[change_id]
            .cancelled
            .clone();
        Ok(
            json!({"change_id": change_id, "cancelled": cancelled, "workers": workers,
            "withdrawn": dropped.withdrawn, "released": released, "drafts": drafts,
            "next": format!("{change_id} is cancelled for good: its branch and commits stay, its step stays unticked and the spec is unchanged. Tell the user what was released. When the user wants the step done another way, submit a new change.")}),
        )
    }

    /// The Ks of a cancelled change: a running K that was working on it is told to stop; a K
    /// with another open assignment gets the next one (its tree switches, the change's work
    /// kept as wip on its branch); a K with none releases its tree of the change through the
    /// remove path (its process stops with it) and leaves the worktree queue. Returns one line
    /// per K for M's note. Example: k3 working on c22 with c23 queued -> ["k3 → c23"]; k4
    /// idle on c22's tree, nothing else -> ["k4 worktree 已释放"].
    fn nmk_cancel_workers(
        &mut self,
        index: usize,
        change_id: &str,
        reason: &str,
        working: &[String],
        trees: &[String],
    ) -> Vec<String> {
        let path = self.slots[index].data.path.clone();
        let mut ks: Vec<String> = working.to_vec();
        ks.extend(trees.iter().filter(|k| !working.contains(k)).cloned());
        let mut lines = Vec::new();
        for worker in ks {
            let next = self.slots[index]
                .data
                .nmk
                .active_assignment(&worker)
                .map(str::to_owned);
            if working.contains(&worker) && self.nmk_host_running(index, &worker) {
                let then = match &next {
                    Some(next) => format!("gsdv 接着把队列里的 {next} 交给你。"),
                    None => "你手上没有别的派工了。".to_owned(),
                };
                self.nmk_notify(
                    index,
                    &worker,
                    None,
                    MailEntry::new(
                        None,
                        format!(
                            "{change_id} 已取消：{reason}，停止这项工作。不要再为它 progress / result / ask；它的分支和提交保留，未提交的改动由 gsdv 以 wip (gsdv) 提交在它的分支上。{then}"
                        ),
                    ),
                );
            }
            let line = match next {
                Some(next) => {
                    self.nmk_advance_queue(index, &worker);
                    format!("{worker} → {next}")
                }
                None => {
                    let state = &self.slots[index].data.nmk;
                    let on_it = state
                        .worktrees
                        .get(&worker)
                        .is_some_and(|tree| tree.change.as_deref() == Some(change_id));
                    let preparing = self
                        .nmk_view(&path)
                        .is_some_and(|view| view.worktree_pending.contains(&worker));
                    if let Some(view) = self.nmk_view_mut(&path)
                        && let Some(at) = view.worktree_queue.iter().position(|k| *k == worker)
                    {
                        view.worktree_queue.remove(at);
                        view.statuses.remove(&worker);
                    }
                    if on_it && !preparing {
                        self.nmk_remove_worktree(index, &worker);
                        format!("{worker} worktree 已释放")
                    } else {
                        format!("{worker} 空闲")
                    }
                }
            };
            lines.push(line);
        }
        lines
    }

    /// Drop every N's drafts about a cancelled change (its review, amend or cancel, answers or
    /// waits of its decisions, waits for it); returns their lines. Example: n-a's `amend c22`
    /// -> ["n-a: 修订 c22：…"].
    fn nmk_drop_change_drafts(&mut self, index: usize, change_id: &str) -> Vec<String> {
        let mut drafts = std::mem::take(&mut self.slots[index].data.nmk.drafts);
        let state = &self.slots[index].data.nmk;
        let nodes = self.nmk_requirements(index);
        let mut dropped = Vec::new();
        drafts.retain(|n, rows| {
            rows.retain(|draft| {
                let about = draft.action.about_change(change_id, state);
                if about {
                    dropped.push(format!("{n}: {}", draft.summary(state, nodes)));
                }
                !about
            });
            !rows.is_empty()
        });
        self.slots[index].data.nmk.drafts = drafts;
        dropped
    }
}

/// M's one note about a cancelled change: who cancelled it and why, what happened to each K,
/// what was withdrawn, released and dropped, and what M must not do now.
/// Example: c22 by n-a, k3 → c23, d5 withdrawn, c24 k5 released -> "[NMK cancel] c22（批量下载）
/// 已由它的 N（n-a）取消：不做了\n- K：k3 → c23\n- 撤回：d5（c22 已取消）\n- 放行等待它的：c24 k5\n…".
#[allow(clippy::too_many_arguments)]
fn cancel_note(
    change_id: &str,
    what: &str,
    by: &str,
    reason: &str,
    dropped: &crate::nmk_cancel::Dropped,
    workers: &[String],
    released: &[String],
    drafts: &[String],
) -> String {
    let mut lines = vec![format!(
        "[NMK cancel] {change_id}（{what}）已由它的 N（{by}）取消：{reason}"
    )];
    if !workers.is_empty() {
        lines.push(format!("- K：{}", workers.join("；")));
    }
    if !dropped.withdrawn.is_empty() {
        lines.push(format!(
            "- 撤回：{}（{}）",
            dropped.withdrawn.join("、"),
            crate::nmk_cancel::withdrawal_reason(change_id)
        ));
    }
    if !released.is_empty() {
        lines.push(format!("- 放行等待它的：{}", released.join("、")));
    }
    let mut gone = Vec::new();
    if let Some(round) = dropped.review {
        gone.push(format!("待验收第 {round} 轮"));
    }
    if dropped.landing {
        gone.push("合入队列".to_owned());
    }
    if dropped.suite {
        gone.push("Suite 运行".to_owned());
    }
    if dropped.awaited {
        gone.push("你的 await".to_owned());
    }
    if !dropped.holds.is_empty() {
        gone.push(format!("阻塞项 {}", dropped.holds.join("；")));
    }
    if !drafts.is_empty() {
        gone.push(format!("待发出 {}", drafts.join("；")));
    }
    if !gone.is_empty() {
        lines.push(format!("- 移出：{}", gone.join("、")));
    }
    lines.push(format!(
        "step 保持未勾选、规格未改，分支和提交保留。不要再为 {change_id} 派工、block 或 escalate；要重做由 step 的 N 提交新变更。"
    ));
    lines.join("\n")
}
