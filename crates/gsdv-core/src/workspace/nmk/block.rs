//! Generic block items in the runtime: produce or refresh one, drop it when its action
//! succeeds, and redo the held action once when the user continues (a click on [Continue]
//! or `done` in the change's N). gsdv continues one by itself only on an event the block is
//! structurally tied to: the change a `depend` names landed, the decision it names was answered
//! or withdrawn (O-53), a prerequisite of the change's part completed (Land and Suite holds,
//! G4=b / O-16). M's free-text `block` stays manual unless it names one change or decision.
use super::*;
use crate::nmk_block::{BlockedAction, Blocks, WaitTarget};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkRole;
use serde_json::json;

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
        self.nmk_hold_waiting(index, change_id, action, reason, None)
    }

    /// [`Self::nmk_hold`] for a hold that names what it waits for (`depend`, M's `block … 等
    /// dX`): the one writer of `waits_for` (a refresh without a target keeps the old one). The
    /// N is told where the hold is settled (O-61): a decision where it is answered, a change
    /// when it lands, not the generic [Continue] / done.
    /// Example: k3 `depend d28` on c34 -> api N hears "等 d28：去 orbit-api / api / task-due 的 N 答复…".
    pub(super) fn nmk_hold_waiting(
        &mut self,
        index: usize,
        change_id: &str,
        action: BlockedAction,
        reason: &str,
        waits: Option<WaitTarget>,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return false;
        };
        let fresh = change
            .blocks
            .hold(action.clone(), reason, crate::file_sink::now_ms());
        if let Some(target) = &waits
            && let Some(block) = change.blocks.iter_mut().find(|b| b.action == action)
        {
            block.waits_for = Some(target.clone());
        }
        let source = change.source_n.clone();
        let (label, id) = change
            .blocks
            .held(&action)
            .map(|block| (block.label(change_id), block.id))
            .unwrap_or_default();
        // A continued action that is held again has had its one try.
        if let Some(view) = self.nmk_view_mut(&path) {
            view.continuing.remove(&id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Block,
            json!({"change": change_id, "action": action, "reason": reason, "new": fresh}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if fresh {
            let how = self.nmk_hold_settles(index, &source, &action, waits.as_ref());
            self.nmk_notify(
                index,
                &source,
                None,
                MailEntry::new(None, format!("{label}\n{how}")),
            );
        }
        fresh
    }

    /// How the N of a held change tells the user to settle it (O-61). A hold on a decision is
    /// answered where the decision lives (here, or the N it was requested from) and goes on by
    /// itself; one on a change goes on when it lands; [Continue] / done would let the K go on
    /// without it. Anything else is the user's to deal with, then [Continue] / done.
    /// Example: d28 requested from the bftc task N -> "等 d28：去 orbit-api / api / task-due
    /// （orbit-api#cmyr/bftc）的 N 答复 …".
    fn nmk_hold_settles(
        &self,
        index: usize,
        source: &str,
        action: &BlockedAction,
        waits: Option<&WaitTarget>,
    ) -> String {
        let who = match action {
            BlockedAction::Work { agent } | BlockedAction::Ready { agent } => agent.as_str(),
            BlockedAction::Land | BlockedAction::Suite => "it",
        };
        // `done` passes over a hold that waits for something; only its own [Continue] lets the
        // K go on without it.
        let skip = format!(
            "`done` here does not touch it. Do not ask the user to click [Continue] on it: that lets {who} go on without it."
        );
        match waits {
            Some(WaitTarget::Decision(id)) => {
                let owner = self.slots[index]
                    .data
                    .nmk
                    .decisions
                    .get(id)
                    .map(|decision| decision.source_n.as_str());
                let place = match owner {
                    Some(owner) if owner == source => {
                        format!("就在你这里答复（你的待确认项 {id}）")
                    }
                    Some(owner) => match self.nmk_requirement(index, owner) {
                        Some(node) if !node.spec_id.is_empty() => {
                            format!("去 {}（{}）的 N 答复", node.path, node.spec_id)
                        }
                        Some(node) => format!("去 {} 的 N 答复", node.path),
                        None => format!("去 {owner} 答复"),
                    },
                    None => "去提出它的 N 那里答复".to_owned(),
                };
                format!(
                    "等 {id}：{place}。用户在那里答复、输入 done 发出后，gsdv 自动放行 {who} 并把答复带给它；{id} 被撤回时同样放行。Tell the user exactly this. {skip}"
                )
            }
            Some(WaitTarget::Change(id)) => format!(
                "等 {id} 合入：{id} 合入目标分支时 gsdv 自动放行 {who}。Tell the user. {skip}"
            ),
            None => "It is in your pending list. Tell the user; once they dealt with it they click [Continue] there or type done here, and gsdv tries it once more.".to_owned(),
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
                let reason = block.reason.lines().next().unwrap_or_default();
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

    /// Every hold that waits for `target`, as (change, block ID).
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
                    .filter(|block| block.waits_for.as_ref() == Some(target))
                    .map(move |block| (id.clone(), block.id))
            })
            .collect()
    }

    /// A change landed: continue once every hold that waits for it (`depend FIX`, O-25).
    /// Example: c7 landed on common main -> k3's "k3 waits for the fix c7" on c8 is released.
    pub(super) fn nmk_release_dependents(&mut self, index: usize, landed: &str) {
        let held = self.nmk_waiting_on(index, &WaitTarget::Change(landed.to_owned()));
        self.nmk_auto_continue(index, held, &format!("{landed} landed"));
    }

    /// A decision was settled (answered by the user's `done`, or withdrawn): continue once every
    /// hold that waits for it (`depend dX`, M's `block … 等 dX`, O-53), in the same step. Each
    /// held K reads the answer (or the withdrawal) in its release note, its M is told, and the
    /// released Ks resume together. A decision still pending releases nothing.
    /// Example: d24 answered "Asia/Shanghai" -> k2 on c29 and k3 on c31 hear "gsdv released the
    /// hold on c29 (k2 waits for decision d24): d24 已答复（n-…-wj47）：Asia/Shanghai. Continue …".
    pub(super) fn nmk_release_decision_waiters(&mut self, index: usize, decision_id: &str) {
        let Some(decision) = self.slots[index].data.nmk.decisions.get(decision_id) else {
            return;
        };
        let why = match (&decision.answer, &decision.withdrawal_reason) {
            // The answer joins the released K's plan basis (O-58), recorded below.
            (Some(answer), _) => format!(
                "{decision_id} 已答复（{}）：{answer}\n这条答复从此是本 plan 的规格依据之一（`gsdv nmk show` 该变更时的 `spec.decisions`），按它做，不用等 amend",
                decision.source_n
            ),
            (None, Some(reason)) => format!(
                "{decision_id} 已撤回：{reason}；不会再有答复，按现有文档继续，仍缺结论时 ask M"
            ),
            (None, None) => return,
        };
        let answer = decision
            .answer
            .clone()
            .map(|text| (decision.source_n.clone(), text));
        let held = self.nmk_waiting_on(index, &WaitTarget::Decision(decision_id.to_owned()));
        if held.is_empty() {
            return;
        }
        if let Some((from, text)) = answer {
            self.nmk_record_released_answers(index, &held, decision_id, &from, &text);
        }
        self.nmk_auto_continue(index, held, &why);
    }

    /// The answer a release carries becomes part of the spec basis of each released K's plan
    /// (O-58): recorded on the change, under the plan the K was dispatched on, before the
    /// release note goes out. Holds of an M (not a K) record nothing.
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
