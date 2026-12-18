//! gsdv picks the K of every dispatch and owns the order of the work waiting for one; M only
//! writes the assignment. The rule, in order:
//! - a change whose branch a K holds (an amend, a return, a redispatch) goes to that K;
//! - otherwise a free K of the change's M (no open or queued work);
//! - otherwise a new K: there is no cap on Ks or worktrees unless the user sets
//!   `GSDV_NMK_MAX_WORKTREES` (then a tree a K may give up, or waiting);
//! - otherwise the dispatch waits in the ledger ([`NmkChange::queued`]) for one of those.
//!
//! Waiting work, here and in each K's own queue, is taken in [`nmk_priority`] order, and a change
//! others wait on that sits behind unrelated work on a busy K moves to a free or new K (its branch
//! moves with it). One owner: only this module writes `queued` and reorders the K queues.
use super::*;
use crate::nmk_block::WaitTarget;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{GSDV_ACTOR, NmkChange, NmkQueued};
use crate::nmk_priority::{self, Priority};
use crate::nmk_socket::Reply;
use crate::{nmk_scheduler, nmk_worktree};
use serde_json::{Value, json};

/// Where gsdv puts a dispatch.
enum Place {
    /// This existing K (it may be parked; the handover unparks it).
    Worker(String),
    /// A new K of the change's M.
    New,
    /// No K now: the dispatch waits.
    Queue,
}

/// Walk limit up a requirement's parents (task, project, …), a guard against a broken projection.
const PARENT_LIMIT: usize = 16;

impl WorkspaceRuntime {
    /// M's dispatch: checked, then given to the K the rule picks, or held until one is there.
    /// Example: m1 dispatches c7 while k1 works on c3 and the cap has room -> new k2 gets c7;
    /// every K busy at the cap -> {"queued": true, "worker_id": null}.
    pub(super) fn nmk_dispatch(
        &mut self,
        index: usize,
        manager: &str,
        change_id: &str,
        text: String,
        plan: u64,
    ) -> Reply {
        if text.trim().is_empty() {
            return Err("assignment instructions must contain text".into());
        }
        self.slots[index]
            .data
            .nmk
            .check_dispatch(manager, change_id, Some(plan))?;
        let rank = self
            .nmk_priorities(index)
            .remove(change_id)
            .unwrap_or_default();
        let worker = match self.nmk_place(index, change_id, rank) {
            Place::Worker(worker) => worker,
            Place::New => self.slots[index].data.nmk.create_worker(manager)?,
            Place::Queue => return Ok(self.nmk_queue_dispatch(index, change_id, text, plan)),
        };
        self.nmk_assign(
            index,
            manager,
            change_id,
            &worker,
            text,
            Some(plan),
            manager,
        )
    }

    /// Hold a dispatch until a K is there for it: only while the user's worktree cap is reached and
    /// no K is free, e.g. c9 plan 0 with `GSDV_NMK_MAX_WORKTREES=4` and four busy Ks.
    fn nmk_queue_dispatch(
        &mut self,
        index: usize,
        change_id: &str,
        text: String,
        plan: u64,
    ) -> Value {
        let cap = nmk_worktree::max_worktrees();
        if let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) {
            change.queued = Some(NmkQueued { text, plan });
        }
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::DispatchQueued,
            json!({"change": change_id, "plan": plan, "cap": cap}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        json!({"change_id": change_id, "plan": plan, "queued": true, "worker_id": null,
            "next": format!("Every K of yours is busy and the user's worktree cap is reached: gsdv hands {change_id} to the first K that frees up (changes others wait on first). Nothing to do; end this turn.")})
    }

    /// The K for a change by the rule (see the module docs). Example: c4 amended, its branch on
    /// k2 -> Worker(k2); a new change with k3 free -> Worker(k3); none free, cap not reached -> New.
    fn nmk_place(&self, index: usize, change_id: &str, rank: Priority) -> Place {
        let state = &self.slots[index].data.nmk;
        let Some(change) = state.changes.get(change_id) else {
            return Place::Queue;
        };
        // The branch holder keeps its context and its tree's history of the change.
        if let Some(holder) = change
            .branches
            .keys()
            .find(|worker| self.nmk_worker_usable(index, &change.manager, worker))
        {
            return Place::Worker(holder.clone());
        }
        self.nmk_spare_worker(index, &change.manager, rank)
    }

    /// A K of `manager` that may take work of priority `rank`: a free one (results nobody rules
    /// on first, then running before parked, then the lowest number), else a new one when a
    /// worktree is there for it; started work waiting for a tree that ranks as high goes first.
    /// Example: k2 free, k1 busy -> Worker(k2); none free, no worktree cap -> New.
    fn nmk_spare_worker(&self, index: usize, manager: &str, rank: Priority) -> Place {
        // A free K's tree goes to a queued K with started work that ranks at least as high.
        if self
            .nmk_worktree_queue_next(index)
            .is_some_and(|(_, queued)| queued >= rank)
        {
            return Place::Queue;
        }
        let state = &self.slots[index].data.nmk;
        let free = state
            .workers
            .iter()
            .filter(|(id, _)| {
                self.nmk_worker_usable(index, manager, id) && nmk_scheduler::worker_free(state, id)
            })
            .min_by_key(|(id, k)| {
                (
                    nmk_scheduler::awaiting_verdict(state, id),
                    k.parked,
                    nmk_scheduler::serial(id),
                )
            });
        if let Some((id, _)) = free {
            Place::Worker(id.clone())
        } else if self.nmk_tree_available(index, rank) {
            Place::New
        } else {
            Place::Queue
        }
    }

    /// Whether `worker` is a K of `manager` gsdv may hand work: not stopped by the breaker or the
    /// user. Example: k3 of m1 stopped from its menu -> false.
    fn nmk_worker_usable(&self, index: usize, manager: &str, worker: &str) -> bool {
        let state = &self.slots[index].data.nmk;
        state
            .workers
            .get(worker)
            .is_some_and(|k| k.manager == manager)
            && !state.unhealthy.contains_key(worker)
            && !state.agent_config(worker).stopped
    }

    /// One scheduling pass: waiting dispatches go to a K, most urgent first, and a change others
    /// wait on that is queued behind unrelated work on a busy K moves to a free or new K.
    /// Cheap when nothing waits. Example: k1 delivered c1, c3 (blocks c4) and c2 queued -> k1
    /// gets c3.
    pub(super) fn nmk_schedule(&mut self, index: usize) {
        let state = &self.slots[index].data.nmk;
        let ready = self
            .nmk_view(&self.slots[index].data.path)
            .is_some_and(|view| view.git_ready);
        if !ready || state.environment_pause.is_some() || *self.workspace_store_paused.borrow() {
            return;
        }
        let mut queued: Vec<String> = state
            .changes
            .iter()
            .filter(|(_, change)| change.queued.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        let stacked: Vec<String> = state
            .workers
            .keys()
            .filter(|id| !state.queued_assignments(id).is_empty())
            .cloned()
            .collect();
        if queued.is_empty() && stacked.is_empty() {
            return;
        }
        let ranks = self.nmk_priorities(index);
        let rank = |id: &str| ranks.get(id).copied().unwrap_or_default();
        queued.sort_by_key(|id| std::cmp::Reverse(rank(id)));
        // Started work waiting for a tree goes before waiting dispatches it outranks.
        self.nmk_serve_worktree_queue(index, queued.first().map(|id| rank(id)));
        for change_id in queued {
            self.nmk_place_queued(index, &change_id, rank(&change_id));
        }
        for worker in stacked {
            self.nmk_move_blocker(index, &worker, &ranks);
        }
    }

    /// Hand one waiting dispatch to its K, or leave it waiting; a dispatch the change outgrew
    /// (amended, cancelled, accepted) is dropped. Example: c9 plan 0 waits, k2 now free -> k2.
    fn nmk_place_queued(&mut self, index: usize, change_id: &str, rank: Priority) {
        let state = &self.slots[index].data.nmk;
        let Some(change) = state.changes.get(change_id) else {
            return;
        };
        let Some(entry) = change.queued.clone() else {
            return;
        };
        let manager = change.manager.clone();
        if let Err(error) = state.check_dispatch(&manager, change_id, Some(entry.plan)) {
            self.slots[index]
                .data
                .nmk
                .changes
                .get_mut(change_id)
                .expect("checked change")
                .queued = None;
            nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::DispatchDropped,
                json!({"change": change_id, "plan": entry.plan, "error": error}),
            );
            self.mark_workspace_store_dirty();
            return;
        }
        let worker = match self.nmk_place(index, change_id, rank) {
            Place::Worker(worker) => worker,
            Place::New => match self.slots[index].data.nmk.create_worker(&manager) {
                Ok(worker) => worker,
                Err(_) => return,
            },
            Place::Queue => return,
        };
        // Signed by M: the assignment is its text, only the K came later.
        if let Err(error) = self.nmk_assign(
            index,
            &manager,
            change_id,
            &worker,
            entry.text,
            Some(entry.plan),
            &manager,
        ) {
            nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::DispatchDropped,
                json!({"change": change_id, "plan": entry.plan, "worker": worker, "error": error}),
            );
        }
    }

    /// Move the most urgent change queued on `worker` to a free or new K when others wait on it
    /// and it outranks the K's active work. Example: k1 on c2 (nobody waits), c5 (c6 waits on
    /// it) queued behind -> c5 and its branch go to new k3.
    fn nmk_move_blocker(&mut self, index: usize, worker: &str, ranks: &BTreeMap<String, Priority>) {
        let state = &self.slots[index].data.nmk;
        let rank = |id: &str| ranks.get(id).copied().unwrap_or_default();
        let Some(active) = state.active_assignment(worker).map(str::to_owned) else {
            return;
        };
        let Some(blocker) = state
            .queued_assignments(worker)
            .into_iter()
            .filter(|id| rank(id).blocks_others() && rank(id) > rank(&active))
            .max_by_key(|id| rank(id))
            .map(str::to_owned)
        else {
            return;
        };
        let change = &state.changes[&blocker];
        let manager = change.manager.clone();
        let plan = change.plan_round();
        let text = change
            .instructions
            .get(worker)
            .unwrap_or(&change.text)
            .clone();
        let target = match self.nmk_spare_worker(index, &manager, rank(&blocker)) {
            Place::Worker(target) => target,
            Place::New => match self.slots[index].data.nmk.create_worker(&manager) {
                Ok(target) => target,
                Err(_) => return,
            },
            Place::Queue => return,
        };
        let moved = self.nmk_assign(
            index,
            &manager,
            &blocker,
            &target,
            text,
            Some(plan),
            GSDV_ACTOR,
        );
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::BlockerMoved,
            json!({"change": blocker, "from": worker, "to": target, "behind": active,
                "dependents": rank(&blocker).dependents, "error": moved.err()}),
        );
    }

    /// Re-sequence the queue of `worker` by priority, leaving the change it was handed (still
    /// open) first: called right before the K gets its next change. Example: k1 queue [c2, c3],
    /// c3 blocks c4 -> [c3, c2].
    pub(super) fn nmk_order_queue(&mut self, index: usize, worker: &str) {
        let state = &self.slots[index].data.nmk;
        let handed = state
            .workers
            .get(worker)
            .and_then(|k| k.active.as_ref())
            .map(|active| active.change.as_str())
            .filter(|change| {
                state
                    .changes
                    .get(*change)
                    .is_some_and(|record| record.worker_has_open_assignment(worker))
            });
        let mut waiting: Vec<String> = state
            .changes
            .iter()
            .filter(|(id, change)| {
                change.worker_has_open_assignment(worker) && Some(id.as_str()) != handed
            })
            .map(|(id, _)| id.clone())
            .collect();
        if waiting.len() < 2 {
            return;
        }
        let ranks = self.nmk_priorities(index);
        let state = &mut self.slots[index].data.nmk;
        let seq = |id: &str| {
            state.changes[id]
                .dispatch_seq
                .get(worker)
                .copied()
                .unwrap_or(0)
        };
        waiting.sort_by_key(|id| {
            (
                std::cmp::Reverse(ranks.get(id).copied().unwrap_or_default()),
                seq(id),
            )
        });
        let ordered: Vec<(String, u64)> = waiting.iter().map(|id| (id.clone(), seq(id))).collect();
        // Already in order: no new numbers (the ledger stays as it is).
        if ordered.windows(2).all(|pair| pair[0].1 < pair[1].1) {
            return;
        }
        for (id, _) in ordered {
            let next = state.next_dispatch_seq();
            if let Some(change) = state.changes.get_mut(&id) {
                change.dispatch_seq.insert(worker.to_owned(), next);
            }
        }
        self.mark_workspace_store_dirty();
    }

    /// Priority of every open change (see [`nmk_priority`]). Example: c4 holds `--wait c3` ->
    /// c3 {dependents 1}.
    pub(super) fn nmk_priorities(&self, index: usize) -> BTreeMap<String, Priority> {
        nmk_priority::rank(&self.nmk_wait_edges(index))
    }

    /// Each open change with the open changes it waits on: the change targets of its holds
    /// (`depend`, `block --wait`) and the open changes below the parts its step lists as `前置`.
    /// Example: c4 `block --wait c3`; c8's step after c2's part -> {c4: {c3}, c8: {c2}, …}.
    fn nmk_wait_edges(&self, index: usize) -> BTreeMap<String, BTreeSet<String>> {
        let state = &self.slots[index].data.nmk;
        let open: BTreeMap<&str, &NmkChange> = state
            .changes
            .iter()
            .filter(|(_, change)| change.open())
            .map(|(id, change)| (id.as_str(), change))
            .collect();
        let mut edges: BTreeMap<String, BTreeSet<String>> = open
            .keys()
            .map(|id| ((*id).to_owned(), BTreeSet::new()))
            .collect();
        for (id, change) in &open {
            for block in &change.blocks {
                for target in block.left(state) {
                    if let WaitTarget::Change(target) = target
                        && target != *id
                        && open.contains_key(target.as_str())
                    {
                        edges.get_mut(*id).expect("open change").insert(target);
                    }
                }
            }
        }
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        // Spec IDs of each open change's node and the nodes above it.
        let chains: Vec<(&str, Vec<String>)> = open
            .iter()
            .map(|(id, change)| (*id, self.nmk_spec_chain(index, change.target())))
            .collect();
        for (id, change) in &open {
            let Some(at) = self
                .nmk_requirement(index, change.target())
                .and_then(|node| graph.find(&node.spec_id))
            else {
                continue;
            };
            let parts: BTreeSet<&str> = graph
                .waits(at)
                .iter()
                .map(|wait| graph.nodes[wait.from].id.as_str())
                .collect();
            if parts.is_empty() {
                continue;
            }
            for (other, chain) in &chains {
                if other != id && chain.iter().any(|spec| parts.contains(spec.as_str())) {
                    edges
                        .get_mut(*id)
                        .expect("open change")
                        .insert((*other).to_owned());
                }
            }
        }
        edges
    }

    /// Spec IDs of a requirement node and its parents, nearest first.
    /// Example: step N of `api#p1/t2/s3` -> ["api#p1/t2/s3", "api#p1/t2", "api#p1"].
    fn nmk_spec_chain(&self, index: usize, node: &str) -> Vec<String> {
        let mut chain = Vec::new();
        let mut at = self.nmk_requirement(index, node);
        while let Some(current) = at {
            if chain.len() >= PARENT_LIMIT {
                break;
            }
            if !current.spec_id.is_empty() {
                chain.push(current.spec_id.clone());
            }
            at = current
                .parent
                .as_deref()
                .and_then(|parent| self.nmk_requirement(index, parent));
        }
        chain
    }
}
