//! Generic block items in the runtime: produce or refresh one, drop it when its action
//! succeeds, and redo the held action once when the user continues (a click on [Continue]
//! or `done` in the change's N). gsdv continues one by itself only on an event the block is
//! structurally tied to: the last change or decision it waits for (K's `depend`, M's `block
//! --wait`) landed, was answered or withdrawn (O-53), a prerequisite of the change's part
//! completed (Land and Suite holds, G4=b / O-16). M's `block --user` is the user's to release.
use super::*;
use crate::nmk_block::{BlockedAction, Blocks, WaitTarget};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkRole;
use serde_json::json;

/// How a hold's targets and user flag are written; [`WorkspaceRuntime::nmk_hold_waiting`] is
/// the one writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum HoldWait {
    /// gsdv's own hold (a refused landing, a worktree failure): what the item has stays,
    /// except a wait that is spent (all done, the action redone and held again): it is dropped
    /// and the hold is the user's.
    Keep,
    /// M's `block` (also `block --hold` on gsdv's own hold): the hold is replaced wholly, e.g.
    /// Set([c11, c13], false) or Set([], true) for `--user`.
    Set(Vec<WaitTarget>, bool),
    /// K's `depend`: one more target for the same held work (a repeat is ignored), and the
    /// hold is no longer the user's, e.g. Add(c7).
    Add(WaitTarget),
}

impl WorkspaceRuntime {
    /// Hold `action` of a change with a reason, or refresh the reason of its item; a new
    /// item tells the change's N. Returns true when it is new.
    /// Example: c84 landing refused by src/a.rs -> item in the N's pending list.
    pub(super) fn nmk_hold(
        &mut self,
        index: usize,
        change_id: &str,
        action: BlockedAction,
        reason: &str,
    ) -> bool {
        self.nmk_hold_waiting(index, change_id, action, reason, HoldWait::Keep)
    }

    /// [`Self::nmk_hold`] for M's `block` and K's `depend`: the one writer of `waits_for` and
    /// `user` (see [`HoldWait`]). The N is told how the hold is settled (O-61)
    /// when it is new, starts waiting (it leaves the pending list there) or stops waiting (now
    /// a pending item there): a decision where it is answered, a change when it lands, the
    /// user's action. Returns true when it is new.
    /// Example: k3 `depend d28` on c34 -> api N hears "等 d28：去 orbit-api / api / task-due 的 N 答复…".
    pub(super) fn nmk_hold_waiting(
        &mut self,
        index: usize,
        change_id: &str,
        action: BlockedAction,
        reason: &str,
        wait: HoldWait,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let Some(held) = state.changes.get(change_id).map(|c| c.blocks.held(&action)) else {
            return false;
        };
        let was_waiting = held.is_some_and(|block| !block.waits_for.is_empty());
        // gsdv redid the action when its last target was done; held again, the wait is over
        // (what it waited for, for the N's notice), e.g. Some("c3").
        let spent = held
            .filter(|block| block.spent(state))
            .map(|block| crate::nmk_block::wait_ids(&block.waits_for));
        // gsdv's own re-hold, not a writer of the wait.
        let kept = wait == HoldWait::Keep;
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return false;
        };
        let fresh = change
            .blocks
            .hold(action.clone(), reason, crate::file_sink::now_ms());
        if let Some(block) = change.blocks.iter_mut().find(|b| b.action == action) {
            match wait {
                HoldWait::Keep => {
                    if spent.is_some() {
                        block.waits_for.clear();
                    }
                }
                HoldWait::Set(targets, user) => {
                    block.user = user;
                    block.waits_for = targets;
                }
                HoldWait::Add(target) => {
                    // A user hold starts a list of its own.
                    if block.user {
                        block.waits_for.clear();
                    }
                    block.user = false;
                    if !block.waits_for.contains(&target) {
                        block.waits_for.push(target);
                    }
                }
            }
        }
        let source = change.source_n.clone();
        let state = &self.slots[index].data.nmk;
        // A hold that waits for nothing is an item awaiting the user: its notice is the one
        // its startup backlog also carries.
        let (label, notice, id, waits, user) = state.changes[change_id]
            .blocks
            .held(&action)
            .map(|block| {
                let label = block.label(change_id, state);
                let notice = block
                    .waits_for
                    .is_empty()
                    .then(|| crate::nmk_digest::hold_entry(change_id, block, state));
                (label, notice, block.id, block.waits_for.clone(), block.user)
            })
            .unwrap_or_default();
        // Back from a spent wait the first line may read as before (the N read it already):
        // say that the redo after the wait was held again, so the N hears it once more.
        let notice = match (notice, &spent) {
            (Some(entry), Some(waited)) if kept => Some(MailEntry::new(
                None,
                format!(
                    "{waited} 已完成，gsdv 重做了一次，仍被挡，回到你的待处理项：\n{}",
                    entry.text
                ),
            )),
            (notice, _) => notice,
        };
        // A waiting hold turned into the user's is a new pending item for the N; a pending one
        // that starts waiting leaves its list, and the N hears how it is settled now.
        let tell = fresh || was_waiting != !waits.is_empty();
        // A continued action that is held again has had its one try.
        if let Some(view) = self.nmk_view_mut(&path) {
            view.continuing.remove(&id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Block,
            json!({"change": change_id, "action": action, "reason": reason, "new": fresh,
                "waits_for": waits, "user": user}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if tell {
            let entry = notice.unwrap_or_else(|| {
                let how = self.nmk_hold_settles(index, &source, change_id, &action, &waits);
                MailEntry::new(None, format!("{label}\n{how}"))
            });
            self.nmk_notify(index, &source, None, entry);
        }
        fresh
    }

    /// How the N of a hold that waits for changes or decisions tells the user it is settled
    /// (O-61); a hold that waits for nothing is told by [`crate::nmk_digest::hold_entry`]. A
    /// hold on decisions is answered where each decision lives (here, or the N it was requested
    /// from), one on changes goes on once they land, by itself when the last one is done.
    /// Example: [d28] requested from the bftc task N -> "等 d28：去 orbit-api / api / task-due
    /// （orbit-api#cmyr/bftc）的 N 答复 …"; [c11, c13] -> "等 c11、c13：c11 合入目标分支；c13 …";
    /// c12's Suite hold on [c2] -> "等 c2 合入：c2 合入目标分支时 gsdv 重做一次 c12 的 Suite …".
    fn nmk_hold_settles(
        &self,
        index: usize,
        source: &str,
        change_id: &str,
        action: &BlockedAction,
        waits: &[WaitTarget],
    ) -> String {
        // What gsdv does when all are done: release held work, or redo its own held action.
        let (who, release) = match action {
            BlockedAction::Work { agent } => (agent.clone(), format!("放行 {agent}")),
            BlockedAction::Ready { agent } => (agent.clone(), format!("重启一次 {agent}")),
            BlockedAction::Land => ("it".to_owned(), format!("重做一次 {change_id} 的合入")),
            BlockedAction::Suite => ("it".to_owned(), format!("重做一次 {change_id} 的 Suite")),
        };
        // Held again after its redo, gsdv's own hold comes back to the pending list.
        let again = match action {
            BlockedAction::Work { .. } => "",
            _ => "；仍被挡就带着新原因回到你的待处理项",
        };
        // A waiting hold is not an item awaiting the user: no [Continue], and `done` passes
        // over it.
        let skip = format!(
            "It is not in your pending list, it has no [Continue], and `done` here does not touch it: {who} goes on by itself once that is done."
        );
        match waits {
            [WaitTarget::Decision(id)] => {
                let place = self.nmk_decision_place(index, source, id);
                let (with, same) = match action {
                    BlockedAction::Work { .. } => (" 并把答复带给它", "放行"),
                    _ => ("", "如此"),
                };
                format!(
                    "等 {id}：{place}。用户在那里答复、输入 done 发出后，gsdv 自动{release}{with}；{id} 被撤回时同样{same}{again}。Tell the user exactly this. {skip}"
                )
            }
            [WaitTarget::Change(id)] => format!(
                "等 {id} 合入：{id} 合入目标分支时 gsdv 自动{release}{again}。Tell the user. {skip}"
            ),
            many => {
                let parts: Vec<String> = many
                    .iter()
                    .map(|target| match target {
                        WaitTarget::Change(id) => format!("{id} 合入目标分支"),
                        WaitTarget::Decision(id) => format!(
                            "{id} {}、输入 done 发出（或被撤回）",
                            self.nmk_decision_place(index, source, id)
                        ),
                    })
                    .collect();
                let then = match action {
                    BlockedAction::Work { .. } => format!("{release}，决策的答复随放行带给它"),
                    _ => format!("{release}{again}"),
                };
                format!(
                    "等 {}：{}。全部完成时 gsdv 自动{then}；完成一项只更新这一条。Tell the user exactly this. {skip}",
                    crate::nmk_block::wait_ids(many),
                    parts.join("；")
                )
            }
        }
    }

    /// Where the user answers decision `id` for the N `source` (O-61).
    /// Example: d28 of the bftc task N -> "去 orbit-api / api / task-due（orbit-api#cmyr/bftc）
    /// 的 N 答复"; a decision of `source` itself -> "就在你这里答复（你的待确认项 d28）".
    fn nmk_decision_place(&self, index: usize, source: &str, id: &str) -> String {
        let owner = self.slots[index]
            .data
            .nmk
            .decisions
            .get(id)
            .map(|decision| decision.source_n.as_str());
        match owner {
            Some(owner) if owner == source => format!("就在你这里答复（你的待确认项 {id}）"),
            Some(owner) => match self.nmk_requirement(index, owner) {
                Some(node) if !node.spec_id.is_empty() => {
                    format!("去 {}（{}）的 N 答复", node.path, node.spec_id)
                }
                Some(node) => format!("去 {} 的 N 答复", node.path),
                None => format!("去 {owner} 答复"),
            },
            None => "去提出它的 N 那里答复".to_owned(),
        }
    }

    /// Drop the item of an action that went through; true when there was one.
    /// Example: c84 landed -> its landing item disappears.
    pub(super) fn nmk_unhold(
        &mut self,
        index: usize,
        change_id: &str,
        action: &BlockedAction,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return false;
        };
        let Some(id) = change.blocks.held(action).map(|block| block.id) else {
            return false;
        };
        change.blocks.release(action);
        if let Some(view) = self.nmk_view_mut(&path) {
            view.continuing.remove(&id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Unblock,
            json!({"change": change_id, "action": action}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        true
    }

    /// The user continues one item: its action is redone once. Landing and Suite items stay
    /// until that try finishes (refreshed when still held, gone when it went through); M's
    /// hold on work is released, since gsdv cannot tell what it waited for.
    /// Example: c84 landing item continued -> the lane tries c84 again.
    pub(super) fn nmk_continue(
        &mut self,
        index: usize,
        change_id: &str,
        id: u64,
    ) -> Result<String, String> {
        let result = self.nmk_redo(index, change_id, id, None);
        self.nmk_resume_workers(index);
        result
    }

    /// The user continues several items at once (`done`): each is redone once, then the
    /// released Ks resume together, so one released K never takes the worktree of another K
    /// released by the same batch (O-47). Example: [c21 k1, c22 k5] -> both unheld, then resumed.
    pub(super) fn nmk_continue_all(
        &mut self,
        index: usize,
        held: Vec<(String, u64)>,
    ) -> Vec<(String, Result<String, String>)> {
        let results = held
            .into_iter()
            .map(|(change, id)| {
                let result = self.nmk_redo(index, &change, id, None);
                (change, result)
            })
            .collect();
        self.nmk_resume_workers(index);
        results
    }

    /// Redo a held action once: `auto` is None for the user's [Continue] / `done` (journal
    /// `continue`), or the event gsdv continued it on (journal `auto_continue`).
    /// Example: (c8, 7313, Some("c7 landed")) -> k3 hears "gsdv released the hold on c8 …".
    fn nmk_redo(
        &mut self,
        index: usize,
        change_id: &str,
        id: u64,
        auto: Option<&str>,
    ) -> Result<String, String> {
        let path = self.slots[index].data.path.clone();
        let change = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .ok_or("Unknown change")?;
        let block = change
            .blocks
            .iter()
            .find(|block| block.id == id)
            .cloned()
            .ok_or("This block item is gone")?;
        let state = &self.slots[index].data.nmk;
        let label = block.label(change_id, state);
        // What it waited for and why, for the release note.
        let reason = block.reason_line(state);
        let plan = change.plan_round();
        let manager = change.manager.clone();
        match auto {
            None => nmk_journal::record(
                &path,
                NmkEvent::Continue,
                json!({"change": change_id, "action": block.action}),
            ),
            Some(why) => nmk_journal::record(
                &path,
                NmkEvent::AutoContinue,
                json!({"change": change_id, "action": block.action, "block": id, "why": why}),
            ),
        }
        // A continue is one of the moments the shared checkout is looked at (the user may have
        // committed or switched back) and a deferred check-off is tried.
        self.slots[index].nmk.get_or_insert_default().tick_retry = true;
        self.nmk_probe_repos(index);
        match &block.action {
            BlockedAction::Land => {
                self.slots[index]
                    .nmk
                    .get_or_insert_default()
                    .continuing
                    .insert(id);
                self.nmk_run_merge(index);
            }
            BlockedAction::Suite => {
                self.slots[index]
                    .nmk
                    .get_or_insert_default()
                    .continuing
                    .insert(id);
                self.nmk_suite_dispatch(index, change_id);
            }
            BlockedAction::Ready { agent } => {
                // Redo the launch once; the new generation's connect check holds it again if
                // it still does not connect.
                self.nmk_unhold(index, change_id, &block.action);
                let agent = agent.clone();
                self.stop_nmk_node(index, &agent);
                self.launch_nmk_node(index, &agent, true)?;
            }
            BlockedAction::Work { agent } => {
                self.nmk_unhold(index, change_id, &block.action);
                let text = match auto {
                    None => format!(
                        "The user released the hold on {change_id} ({reason}). Continue the work."
                    ),
                    Some(why) => format!(
                        "gsdv released the hold on {change_id} ({reason}): {why}. Continue the work."
                    ),
                };
                let rebuild = self.nmk_rebuild_note(index, change_id, agent);
                self.nmk_notify(
                    index,
                    agent,
                    None,
                    MailEntry::new(Some((change_id, plan)), format!("{text}{rebuild}")),
                );
                if NmkRole::of(agent) == Some(NmkRole::K) {
                    if agent != &manager {
                        self.nmk_notify(index, &manager, None, MailEntry::new(None, text));
                    }
                    // The held K was not resumed; it starts (or takes the change) once the
                    // caller resumes workers, after every hold of its batch is released.
                    self.nmk_advance_queue(index, agent);
                }
            }
        }
        self.mark_nmk_topology_dirty(index);
        Ok(label)
    }

    /// What a released K without a worktree is told about its work (O-47): the tree was taken
    /// back while it waited, its uncommitted work is the `wip (gsdv)` commit on its branch, and
    /// the tree is rebuilt from that branch with the target branch merged in. Empty for a K that
    /// still has its tree (or an M). Example: k1 on c21 -> " You have no worktree now: …
    /// nmk/main-home-stats-2a5436 … merges main into it …".
    fn nmk_rebuild_note(&self, index: usize, change_id: &str, agent: &str) -> String {
        let state = &self.slots[index].data.nmk;
        if NmkRole::of(agent) != Some(NmkRole::K) || state.worktrees.contains_key(agent) {
            return String::new();
        }
        let change = state.changes.get(change_id);
        let branch = change
            .and_then(|change| change.branches.get(agent))
            .map_or_else(|| "your branch".to_owned(), |branch| format!("`{branch}`"));
        let target = change.and_then(|change| change.base.as_ref()).map_or_else(
            || "its target branch".to_owned(),
            |base| format!("`{}`", base.branch),
        );
        format!(
            " You have no worktree now: gsdv takes one back from a K that waits idle when another K needs the slot. Uncommitted work, if any, is the commit `wip (gsdv)` on {branch}; gsdv rebuilds the tree from that branch and merges {target} (with what landed meanwhile) into it before you continue. Conflict markers, if any, come in a separate note."
        )
    }

    /// Continue holds once by gsdv itself, on an event that may have removed their cause:
    /// `held` lists (change, block ID). Journaled as `auto_continue` with the event. A hold that
    /// still waits for changes or decisions is skipped: its waits own it.
    /// Example: prerequisites done -> [("c8", 7313)] redoes c8's held Suite gate; c9's Suite
    /// waiting for c1 (open) is left alone.
    pub(super) fn nmk_auto_continue(&mut self, index: usize, held: Vec<(String, u64)>, why: &str) {
        // A hold that still waits is continued only by its waits (single owner).
        let state = &self.slots[index].data.nmk;
        let held: Vec<(String, u64)> = held
            .into_iter()
            .filter(|(change, id)| {
                !state
                    .changes
                    .get(change)
                    .and_then(|entry| entry.blocks.iter().find(|block| block.id == *id))
                    .is_some_and(|block| block.waiting(state))
            })
            .collect();
        for (change, id) in held {
            if let Err(error) = self.nmk_redo(index, &change, id, Some(why)) {
                log::warn!("auto continue {change}: {error}");
            }
        }
        // Released Ks resume together (see `nmk_continue_all`).
        self.nmk_resume_workers(index);
    }

    /// Every hold that waits for `target` (among others or alone), as (change, block ID).
    /// Example: Decision("d24") with k2 on c29 and k3 on c31 -> [("c29", 7313), ("c31", 9120)].
    fn nmk_waiting_on(&self, index: usize, target: &WaitTarget) -> Vec<(String, u64)> {
        self.slots[index]
            .data
            .nmk
            .changes
            .iter()
            .flat_map(|(id, change)| {
                change
                    .blocks
                    .iter()
                    .filter(|block| block.waits_for.contains(target))
                    .map(move |block| (id.clone(), block.id))
            })
            .collect()
    }

    /// `target` is done in the ledger (landed, answered or withdrawn, `why` says which): every
    /// waiting hold is checked against the ledger. One whose targets are all done is continued
    /// once (`auto_continue`, its note also carries the outcome of the other decisions it waited
    /// for; gsdv's own held action is redone); one that waits for `target` among others still
    /// open is only refreshed (`wait_done`, its label shows what is left), so nobody is told.
    /// A pending decision whose N waited for `target` is refreshed the same way; with all done it
    /// is back in the user's list and its N reads it once more with the outcomes. Released Ks
    /// resume together.
    /// Example: c11 landed, k5 waits for [c11, c13] -> label 「…（还剩 c13）」; then c13 landed ->
    /// k5 hears "gsdv released the hold on c15 (等 c11、c13 合入): c13 landed. …"; d46 answered,
    /// d40 waited for it -> d40's N hears "report d40 …\n\n[等待结束] d40 等的都已完成：…".
    fn nmk_release_target(&mut self, index: usize, target: &WaitTarget, why: &str) {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let mut released = Vec::new();
        let mut refreshed = Vec::new();
        for (id, change) in &state.changes {
            for block in change.blocks.iter().filter(|b| !b.waits_for.is_empty()) {
                let left = block.left(state);
                // gsdv's own held action was redone when its last target was done (a spent
                // hold stays until that try ends); only `target` itself redoes it.
                let redone = matches!(block.action, BlockedAction::Land | BlockedAction::Suite)
                    && !block.waits_for.contains(target);
                if left.is_empty() {
                    if !redone {
                        released.push((id.clone(), block.id, block.waits_for.clone()));
                    }
                } else if block.waits_for.contains(target) {
                    refreshed.push(json!({"change": id, "block": block.id,
                        "done": target.id(), "left": left}));
                }
            }
        }
        // Decisions back in the user's list, as (decision, its N).
        let mut returned = Vec::new();
        for (id, decision) in &state.decisions {
            if !decision.waits_for.contains(target) || !state.decision_pending(decision) {
                continue;
            }
            let left = crate::nmk_block::left(&decision.waits_for, state);
            if left.is_empty() {
                returned.push((id.clone(), decision.source_n.clone()));
            }
            refreshed.push(json!({"decision": id, "done": target.id(), "left": left}));
        }
        if released.is_empty() && refreshed.is_empty() {
            return;
        }
        for row in refreshed {
            nmk_journal::record(&path, NmkEvent::WaitDone, row);
        }
        // Nothing stored changes for a refresh; only what is shown.
        self.mark_nmk_topology_dirty(index);
        for (id, source) in returned {
            let state = &self.slots[index].data.nmk;
            let entry = state
                .decisions
                .get(&id)
                .and_then(|decision| crate::nmk_digest::decision_entry(&id, decision, state));
            if let Some(entry) = entry {
                self.nmk_notify(index, &source, None, entry);
            }
        }
        if released.is_empty() {
            return;
        }
        for (change, id, waited) in released {
            let note = self.nmk_release_note(index, &waited, target, why);
            if let Err(error) = self.nmk_redo(index, &change, id, Some(&note)) {
                log::warn!("auto continue {change}: {error}");
            }
        }
        // Released Ks resume together (see `nmk_continue_all`).
        self.nmk_resume_workers(index);
    }

    /// The note of a hold released when `done` was done: `why`, then the outcome of every other
    /// decision the hold waited for, settled before (its answer reaches the K here, O-58).
    /// Example: ([d3, c13], c13, "c13 landed") with d3 answered -> "c13 landed\nd3 已答复（…）：…".
    fn nmk_release_note(
        &self,
        index: usize,
        waited: &[WaitTarget],
        done: &WaitTarget,
        why: &str,
    ) -> String {
        let mut note = why.to_owned();
        for target in waited.iter().filter(|target| *target != done) {
            if let WaitTarget::Decision(id) = target
                && let Some(outcome) = self.nmk_decision_outcome(index, id)
            {
                note.push('\n');
                note.push_str(&outcome);
            }
        }
        note
    }

    /// What a settled decision tells the Ks it releases: its answer (part of their plan basis,
    /// O-58) or its withdrawal; None while it is open.
    /// Example: d24 answered "Asia/Shanghai" -> Some("d24 已答复（n-…-wj47）：Asia/Shanghai\n…").
    fn nmk_decision_outcome(&self, index: usize, decision_id: &str) -> Option<String> {
        let decision = self.slots[index].data.nmk.decisions.get(decision_id)?;
        match (&decision.answer, &decision.withdrawal_reason) {
            (Some(answer), _) => Some(format!(
                "{decision_id} 已答复（{}）：{answer}\n这条答复从此是本 plan 的规格依据之一（`gsdv nmk show` 该变更时的 `spec.decisions`），按它做，不用等 amend",
                decision.source_n
            )),
            (None, Some(reason)) => Some(format!(
                "{decision_id} 已撤回：{reason}；不会再有答复，按现有文档继续，仍缺结论时 ask M"
            )),
            (None, None) => None,
        }
    }

    /// A change landed: it is done for every hold that waits for it (`depend FIX`, M's `block`,
    /// O-25); holds whose targets are all done continue once.
    /// Example: c7 landed on common main -> k3's "等 c7 合入" on c8 is released.
    pub(super) fn nmk_release_dependents(&mut self, index: usize, landed: &str) {
        let target = WaitTarget::Change(landed.to_owned());
        self.nmk_release_target(index, &target, &format!("{landed} landed"));
    }

    /// A change was cancelled by its N: it is done for every hold and decision that waits for
    /// it, with `why` as the outcome the waiters read; they decide what to do next.
    /// Example: ("c22", "c22 已取消：不做了") -> k5's "等 c22 合入" on c24 is released with that
    /// note; d9 waiting for c22 is back in its N's list.
    pub(super) fn nmk_release_cancelled(&mut self, index: usize, cancelled: &str, why: &str) {
        let target = WaitTarget::Change(cancelled.to_owned());
        self.nmk_release_target(index, &target, why);
    }

    /// A decision was settled (answered by the user's `done`, or withdrawn): it is done for every
    /// hold that waits for it (`depend dX`, M's `block … 等 dX`, O-53), in the same step. Its
    /// answer joins the plan basis of each held K now (O-58); a K released by it, or later by
    /// the last thing it waits for, reads the answer (or the withdrawal) in its release note,
    /// its M is told, and the released Ks resume together. A decision still pending does nothing.
    /// Example: d24 answered "Asia/Shanghai" -> k2 on c29 and k3 on c31 hear "gsdv released the
    /// hold on c29 (k2 waits for decision d24): d24 已答复（n-…-wj47）：Asia/Shanghai. Continue …".
    pub(super) fn nmk_release_decision_waiters(&mut self, index: usize, decision_id: &str) {
        let Some(why) = self.nmk_decision_outcome(index, decision_id) else {
            return;
        };
        let target = WaitTarget::Decision(decision_id.to_owned());
        let held = self.nmk_waiting_on(index, &target);
        let decision = &self.slots[index].data.nmk.decisions[decision_id];
        if !held.is_empty()
            && let Some(text) = decision.answer.clone()
        {
            let from = decision.source_n.clone();
            self.nmk_record_released_answers(index, &held, decision_id, &from, &text);
        }
        self.nmk_release_target(index, &target, &why);
    }

    /// The answer of a decision a hold waited for becomes part of the spec basis of each held
    /// K's plan (O-58): recorded on the change, under the plan the K was dispatched on, when the
    /// answer is sent (before any release note goes out). Holds of an M record nothing.
    /// Example: d28 releases k3 on c34 (dispatched on plan 0) -> c34 plan_answers {0: [d28]}.
    fn nmk_record_released_answers(
        &mut self,
        index: usize,
        held: &[(String, u64)],
        decision_id: &str,
        from: &str,
        text: &str,
    ) {
        let state = &mut self.slots[index].data.nmk;
        let mut recorded = false;
        for (change_id, id) in held {
            let Some(change) = state.changes.get(change_id) else {
                continue;
            };
            let Some(BlockedAction::Work { agent }) = change
                .blocks
                .iter()
                .find(|block| block.id == *id)
                .map(|block| &block.action)
            else {
                continue;
            };
            if NmkRole::of(agent) != Some(NmkRole::K) {
                continue;
            }
            let plan = change
                .dispatch_rounds
                .get(agent)
                .copied()
                .unwrap_or_else(|| change.plan_round());
            let answer = crate::nmk_model::NmkPlanAnswer {
                decision: decision_id.to_owned(),
                from: from.to_owned(),
                worker: agent.clone(),
                answer: text.to_owned(),
            };
            recorded |= state.record_plan_answer(change_id, plan, answer);
        }
        if recorded {
            self.mark_workspace_store_dirty();
        }
    }

    /// Continue the item the user clicked, e.g. [Continue] on "c84 合入被挡".
    pub(super) fn nmk_continue_clicked(&mut self, path: &Path, change_id: &str, id: u64) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if self.slots[index].data.nmk.environment_pause.is_some()
            || *self.workspace_store_paused.borrow()
        {
            self.push_toast(
                "NMK is paused; resume it before continuing",
                ToastLevel::Warning,
            );
            return;
        }
        if let Err(error) = self.nmk_continue(index, change_id, id) {
            self.push_toast(error, ToastLevel::Warning);
        }
        self.mark_render_dirty();
    }
}
