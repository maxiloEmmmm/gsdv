//! Holds on a change's actions in the runtime: produce or refresh one, drop it when its action
//! goes through, release it once everything it waits for is done (level-driven, for active documents: checked after
//! every command and every finished job, so whoever settled the last target needs not know),
//! and redo gsdv's own held action when the change's M continues it.
use super::*;
use crate::nmk_block::{BlockedAction, Blocks, WaitTarget};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{MailKind, QState};
use crate::nmk_verify::Ran;
use serde_json::json;

/// How a hold's targets are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum HoldWait {
    /// gsdv's own hold (a refused landing, a failed worktree): its targets stay as they are.
    Keep,
    /// M's `block`: the targets are replaced wholly, e.g. Set([c11, d9]).
    Set(Vec<WaitTarget>),
    /// K's `depend`: more targets for the same held work, e.g. Add([c7]).
    Add(Vec<WaitTarget>),
}

impl WorkspaceRuntime {
    /// The unfinished prerequisites (`前置`) of a change's step or a node above it, and the steps its
    /// joint acceptance waits for, each with the
    /// open changes that develop it: the change lands only after them. Example: c12 on a step
    /// after part pkg#a1b2, c6 developing a step of it -> [("pkg#a1b2", ["c6"])]; none -> [].
    pub(super) fn nmk_prerequisites(
        &self,
        index: usize,
        change: &str,
    ) -> Vec<(String, Vec<String>)> {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return Vec::new();
        };
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let Some(record) = ledger.changes.get(change) else {
            return Vec::new();
        };
        let at = graph.find(&record.node);
        let waits = at.map(|at| graph.waits(at)).unwrap_or_default();
        waits
            .iter()
            .filter(|wait| !graph.done(wait.from))
            .map(|wait| graph.nodes[wait.from].id.clone())
            .chain(self.nmk_joint_left(index, change))
            .map(|part| {
                let open = ledger
                    .changes
                    .iter()
                    .filter(|(id, other)| id.as_str() != change && other.is_open())
                    .filter(|(_, other)| crate::nmk_ledger::at_or_below(&other.node, &part))
                    .map(|(id, _)| id.clone())
                    .collect();
                (part, open)
            })
            .collect()
    }

    /// The targets a hold on `change` may wait for, refused when it would wait in a circle
    /// through holds or prerequisites. Example: ("c8", ["c7"]) with c7 waiting for c8 -> Err.
    pub(super) fn nmk_wait_targets(
        &self,
        index: usize,
        change: &str,
        ids: &[String],
    ) -> Result<Vec<WaitTarget>, String> {
        self.nmk_ledger(index)?.wait_targets(change, ids, |id| {
            let parts = self.nmk_prerequisites(index, id);
            parts.into_iter().flat_map(|(_, open)| open).collect()
        })
    }

    /// Hold `action` of a change with a reason, or refresh the reason of its item; true when
    /// it is new. Example: c84's landing refused by an edited src/a.rs -> held "uncommitted …".
    pub(super) fn nmk_hold(
        &mut self,
        index: usize,
        change: &str,
        action: BlockedAction,
        reason: &str,
    ) -> bool {
        self.nmk_hold_waiting(index, change, action, reason, HoldWait::Keep)
    }

    /// [`Self::nmk_hold`] with targets to wait for: the one writer of `waits_for`.
    /// Example: k13 `depend c7 d3` on c8 -> c8's Work waiting for [c7, d3].
    pub(super) fn nmk_hold_waiting(
        &mut self,
        index: usize,
        change: &str,
        action: BlockedAction,
        reason: &str,
        wait: HoldWait,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return false;
        };
        let Some(record) = ledger.changes.get_mut(change) else {
            return false;
        };
        let fresh = record
            .blocks
            .hold(action.clone(), reason, crate::file_sink::now_ms());
        let mut waits = Vec::new();
        if let Some(block) = record.blocks.iter_mut().find(|b| b.action == action) {
            match wait {
                HoldWait::Keep => {}
                HoldWait::Set(targets) => block.waits_for = targets,
                HoldWait::Add(targets) => {
                    for target in targets {
                        if !block.waits_for.contains(&target) {
                            block.waits_for.push(target);
                        }
                    }
                }
            }
            waits = block.waits_for.clone();
        }
        nmk_journal::record(
            &path,
            NmkEvent::Block,
            json!({"change": change, "action": action, "reason": reason, "new": fresh,
                "waits_for": waits}),
        );
        self.mark_render_dirty();
        fresh
    }

    /// Drop the item of an action that went through; true when there was one.
    /// Example: c84 landed -> its landing item disappears.
    pub(super) fn nmk_unhold(
        &mut self,
        index: usize,
        change: &str,
        action: &BlockedAction,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let held = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change))
            .is_some_and(|record| record.blocks.held(action).is_some());
        if !held {
            return false;
        }
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return false;
        };
        if let Some(record) = ledger.changes.get_mut(change) {
            record.blocks.release(action);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Unblock,
            json!({"change": change, "action": action}),
        );
        true
    }

    /// Release once every hold whose targets are all done: held work is told on its change
    /// (one DependencyMet mail, the K reads it, its M sees one wake line), a held landing is
    /// tried again. Example: k13 waited for c7 and d3; d3 answered, then c7 landed -> one mail
    /// "c7 已合入；d3 已答复：…" on c8.
    pub(super) fn nmk_release_waits(&mut self, index: usize) {
        self.nmk_release_joint(index);
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let mut released = Vec::new();
        let active = ledger.changes.iter();
        for (id, change) in active.filter(|(_, change)| ledger.active(&change.node)) {
            for block in &change.blocks {
                if !block.waits_for.is_empty()
                    && block
                        .waits_for
                        .iter()
                        .all(|target| ledger.wait_done(target))
                {
                    let outcomes: Vec<String> = block
                        .waits_for
                        .iter()
                        .map(|target| match target {
                            WaitTarget::Change(c) => match ledger.changes.get(c) {
                                Some(other) if other.cancelled.is_some() => {
                                    format!("{c} 已取消")
                                }
                                _ => format!("{c} 已合入"),
                            },
                            WaitTarget::Question(d) => match ledger.questions.get(d) {
                                Some(question) => match &question.state {
                                    QState::Answered { answer, .. } => {
                                        format!("{d} 已答复：{answer}")
                                    }
                                    QState::Withdrawn { reason, .. } => {
                                        format!("{d} 已撤回：{reason}")
                                    }
                                    QState::Rejected { reason, .. } => {
                                        format!("{d} 被拒绝：{reason}")
                                    }
                                    QState::Pending => format!("{d} 已结束"),
                                },
                                None => format!("{d} 已结束"),
                            },
                        })
                        .collect();
                    released.push((id.clone(), change.m.clone(), block.action.clone(), outcomes));
                }
            }
        }
        if released.is_empty() {
            return;
        }
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let mut land = false;
        for (change, m, action, outcomes) in released {
            self.nmk_unhold(index, &change, &action);
            let why = outcomes.join("；");
            nmk_journal::record(
                &path,
                NmkEvent::Continue,
                json!({"change": change, "action": action, "by": "gsdv", "why": why}),
            );
            match action {
                BlockedAction::Land => land = true,
                // Its waits are only the worktree's own: none.
                BlockedAction::Worktree => {}
                BlockedAction::Work => {
                    let who = self
                        .nmk_ledger(index)
                        .map(|ledger| ledger.worker(&change).to_owned())
                        .unwrap_or_default();
                    let text = format!(
                        "[等待结束] {change}：{who} 等的都已完成（{why}）。接着做 {change}，先 `inbox` 看全文。"
                    );
                    if let Ok(ledger) = self.nmk_ledger_mut(index)
                        && let Err(error) = ledger.append_mail(
                            &m,
                            Some(&change),
                            MailKind::DependencyMet,
                            &text,
                            now,
                        )
                    {
                        log::warn!("NMK could not mail the end of {change}'s wait: {error}");
                    }
                }
            }
        }
        if land {
            self.nmk_run_merge(index);
        }
    }

    /// M's `continue C`: redo once every hold of the change that waits for nothing (gsdv's own:
    /// a refused landing, a failed worktree). Without such a hold, the waits of `block` and
    /// `depend` end now: what they waited for is not needed any more. A landing is tried again,
    /// once `tests` passed; held work is released (a worktree is built again when its K asks).
    /// Example: c84's landing held -> tried again; c8's work waiting for c7 -> "不再等 c7".
    pub(super) fn nmk_continue(
        &mut self,
        index: usize,
        change: &str,
        tests: Vec<Ran>,
    ) -> Result<Vec<String>, String> {
        let ledger = self.nmk_ledger(index)?;
        let record = ledger
            .changes
            .get(change)
            .ok_or_else(|| format!("no change {change}"))?;
        let own = record.blocks.iter().any(|block| block.waits_for.is_empty());
        let held: Vec<(BlockedAction, String)> = record
            .blocks
            .iter()
            .filter(|block| !own || block.waits_for.is_empty())
            .map(|block| {
                let ids: Vec<&str> = block.waits_for.iter().map(|wait| wait.id()).collect();
                let why = match ids.is_empty() {
                    true => block.reason.clone(),
                    false => format!("不再等 {}", ids.join("、")),
                };
                (block.action.clone(), why)
            })
            .collect();
        if held.is_empty() {
            return Err(format!("{change} has nothing held"));
        }
        let lands = held
            .iter()
            .any(|(action, _)| *action == BlockedAction::Land);
        if !lands && !tests.is_empty() {
            return Err(format!("{change} 现在不是在等合入，没有要先跑的测试"));
        }
        let path = self.slots[index].data.path.clone();
        let mut continued = Vec::new();
        for (action, reason) in held {
            nmk_journal::record(
                &path,
                NmkEvent::Continue,
                json!({"change": change, "action": action, "by": "m"}),
            );
            self.nmk_unhold(index, change, &action);
            continued.push(match &action {
                BlockedAction::Land => format!("合入（{reason}）"),
                BlockedAction::Work | BlockedAction::Worktree => reason,
            });
        }
        if lands {
            self.nmk_go_on(index, change, tests);
        }
        self.nmk_line(index).tick_retry_at.clear();
        self.nmk_probe_repos(index);
        self.nmk_run_merge(index);
        Ok(continued)
    }
}
