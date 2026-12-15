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
    /// gsdv's own hold (a refused landing, a worktree failure): what the item has stays.
    Keep,
    /// M's `block`: the hold is replaced wholly, e.g. Set([c11, c13], false) or Set([], true)
    /// for `--user`.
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

    /// [`Self::nmk_hold`] for M's `block` and K's `depend`: the one writer of `waits_for`,
    /// `waited_for` and `user` (see [`HoldWait`]). The N is told how the hold is settled (O-61)
    /// when it is new or just stopped waiting (now a pending item there): a decision where it
    /// is answered, a change when it lands, the user's action. Returns true when it is new.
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
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return false;
        };
        let was_waiting = change
            .blocks
            .held(&action)
            .is_some_and(|block| !block.waits_for.is_empty());
        let fresh = change
            .blocks
            .hold(action.clone(), reason, crate::file_sink::now_ms());
        if let Some(block) = change.blocks.iter_mut().find(|b| b.action == action) {
            match wait {
                HoldWait::Keep => {}
                HoldWait::Set(targets, user) => {
                    block.user = user;
                    block.waited_for = targets.clone();
                    block.waits_for = targets;
                }
                HoldWait::Add(target) => {
                    // A user hold, or one whose targets were all done, starts a new list.
                    if block.user || block.waits_for.is_empty() {
                        block.waited_for.clear();
                    } else if block.waited_for.is_empty() {
                        block.waited_for = block.waits_for.clone();
                    }
                    block.user = false;
                    if !block.waits_for.contains(&target) {
                        block.waits_for.push(target.clone());
                    }
                    if !block.waited_for.contains(&target) {
                        block.waited_for.push(target);
                    }
                }
            }
        }
        let source = change.source_n.clone();
        let (label, id, waits, user) = change
            .blocks
            .held(&action)
            .map(|block| {
                let label = block.label(change_id);
                (label, block.id, block.waits_for.clone(), block.user)
            })
            .unwrap_or_default();
        // A waiting hold turned into the user's is a new pending item for the N.
        let tell = fresh || (was_waiting && waits.is_empty());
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
            let how = self.nmk_hold_settles(index, &source, &action, &waits, user);
            self.nmk_notify(
                index,
                &source,
                None,
                MailEntry::new(None, format!("{label}\n{how}")),
            );
        }
        fresh
    }

    /// How the N of a held change tells the user to settle it (O-61). A hold on decisions is
    /// answered where each decision lives (here, or the N it was requested from), one on changes
    /// goes on once they land, by itself when the last one is done; [Continue] would let the K
    /// go on without them. Anything else is the user's to deal with, then [Continue] / done.
    /// Example: [d28] requested from the bftc task N -> "等 d28：去 orbit-api / api / task-due
    /// （orbit-api#cmyr/bftc）的 N 答复 …"; [c11, c13] -> "等 c11、c13：c11 合入目标分支；c13 …".
    fn nmk_hold_settles(
        &self,
        index: usize,
        source: &str,
        action: &BlockedAction,
        waits: &[WaitTarget],
        user: bool,
    ) -> String {
        let who = match action {
            BlockedAction::Work { agent } | BlockedAction::Ready { agent } => agent.as_str(),
            BlockedAction::Land | BlockedAction::Suite => "it",
        };
        // A waiting hold is not a pending item and `done` passes over it; only its own
        // [Continue] lets the K go on without what it waits for.
        let skip = format!(
            "It is not in your pending list and `done` here does not touch it. Do not ask the user to click [Continue] on it: that lets {who} go on without it."
        );
        match waits {
            [] if user => format!(
                "It is in your pending list: only the user can clear it, the reason is what they must do. Tell the user exactly that; once it is done they click [Continue] there or type done here, and gsdv releases {who}."
            ),
            [] => "It is in your pending list. Tell the user; once they dealt with it they click [Continue] there or type done here, and gsdv tries it once more.".to_owned(),
            [WaitTarget::Decision(id)] => {
                let place = self.nmk_decision_place(index, source, id);
                format!(
                    "等 {id}：{place}。用户在那里答复、输入 done 发出后，gsdv 自动放行 {who} 并把答复带给它；{id} 被撤回时同样放行。Tell the user exactly this. {skip}"
                )
            }
            [WaitTarget::Change(id)] => format!(
                "等 {id} 合入：{id} 合入目标分支时 gsdv 自动放行 {who}。Tell the user. {skip}"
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
                format!(
                    "等 {}：{}。全部完成时 gsdv 自动放行 {who}，决策的答复随放行带给它；完成一项只更新这一条。Tell the user exactly this. {skip}",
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
        let label = block.label(change_id);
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
                let reason = block.reason_line();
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
    /// `held` lists (change, block ID). Journaled as `auto_continue` with the event.
    /// Example: c7 landed -> [("c8", 7313)] continues k3's `depend c7` hold.
    pub(super) fn nmk_auto_continue(&mut self, index: usize, held: Vec<(String, u64)>, why: &str) {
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

    /// `target` is done (landed, answered or withdrawn, `why` says which): take it out of every
    /// hold's list. A hold left with nothing to wait for is continued once (`auto_continue`, its
    /// note also carries the outcome of the other decisions it waited for); one still waiting is
    /// only refreshed (`wait_done`), so nobody is told. Released Ks resume together.
    /// Example: c11 landed, k5 waits for [c11, c13] -> [c13] (label 「…（还剩 c13）」); then c13
    /// landed -> k5 hears "gsdv released the hold on c15 (等 c11、c13 合入): c13 landed. …".
    fn nmk_release_target(&mut self, index: usize, target: &WaitTarget, why: &str) {
        let path = self.slots[index].data.path.clone();
        let mut released = Vec::new();
        let mut refreshed = Vec::new();
        for (id, change) in self.slots[index].data.nmk.changes.iter_mut() {
            for block in change.blocks.iter_mut() {
                if !block.waits_for.contains(target) {
                    continue;
                }
                // Keep every target given for the label and the note (an item without the full
                // list gets it now, before this one leaves the open list).
                if block.waited_for.is_empty() {
                    block.waited_for = block.waits_for.clone();
                }
                block.waits_for.retain(|waited| waited != target);
                if block.waits_for.is_empty() {
                    released.push((id.clone(), block.id, block.waited_for.clone()));
                } else {
                    refreshed.push(json!({"change": id, "block": block.id,
                        "done": target.id(), "left": block.waits_for}));
                }
            }
        }
        if released.is_empty() && refreshed.is_empty() {
            return;
        }
        for row in refreshed {
            nmk_journal::record(&path, NmkEvent::WaitDone, row);
        }
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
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

    /// The note of a hold released by `done`: `why`, then the outcome of every other decision
    /// the hold waited for, settled before (its answer reaches the K here, O-58).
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

    /// A change landed: drop it from every hold that waits for it (`depend FIX`, M's `block`,
    /// O-25); holds left with nothing to wait for continue once.
    /// Example: c7 landed on common main -> k3's "等 c7 合入" on c8 is released.
    pub(super) fn nmk_release_dependents(&mut self, index: usize, landed: &str) {
        let target = WaitTarget::Change(landed.to_owned());
        self.nmk_release_target(index, &target, &format!("{landed} landed"));
    }

    /// A decision was settled (answered by the user's `done`, or withdrawn): drop it from every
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
        if held.is_empty() {
            return;
        }
        let decision = &self.slots[index].data.nmk.decisions[decision_id];
        if let Some(text) = decision.answer.clone() {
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
