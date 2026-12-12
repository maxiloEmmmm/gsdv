//! Worker worktrees, driven from the UI drain: one active change per tree (its branch, in the
//! change's repository, G10=a: a K follows its change into any repository), the cap and its
//! queue, installation, removal and the processes left behind.
//!
//! Git runs on the background runtime; the drain only records outcomes.
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_branch::Switch;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{LaneKey, NmkWorktree};
use crate::{nmk_branch, nmk_journal, nmk_procs, nmk_scheduler, nmk_target, nmk_worktree};
use serde_json::json;

/// Idle time before a running K's tree may be taken for a queued K, e.g.
/// `GSDV_NMK_EVICT_IDLE_SECS=30` -> 30 s (default 120).
fn evict_idle() -> Duration {
    Duration::from_secs(
        std::env::var("GSDV_NMK_EVICT_IDLE_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(120),
    )
}

/// A prepared tree: the tree, files with conflict markers, the branch used and its lane.
#[derive(Debug)]
pub struct Prepared {
    /// The tree as installed.
    tree: NmkWorktree,
    /// Files still holding conflict markers after merging the target branch.
    markers: Vec<String>,
    /// Branch actually used, e.g. "nmk/3.2-upload-retry-k3f9aa" when the plain name was taken.
    branch: String,
    /// Lane the branch was cut from (or brought up to date with).
    lane: LaneKey,
}

/// Why a tree could not be prepared.
#[derive(Debug)]
pub enum TreeFailed {
    /// This change cannot get a tree in its repository yet (no target branch, no commit, the
    /// name taken): a block item on the K's work, other repositories go on (design 2.4).
    Blocked(String),
    /// git failed for another reason; NMK pauses as for any delivery failure.
    Error(String),
}

/// Outcome of preparing a worktree.
pub(super) type WorktreeReady = Result<Prepared, TreeFailed>;
impl WorkspaceRuntime {
    /// Make sure `worker`'s tree is on the branch of its active change before it runs.
    /// Returns true when the K must wait: its tree is being prepared, or the cap is reached
    /// and it queues for a slot. A tree already on that change and plan is kept as is; a tree
    /// whose change moved to a newer plan (a return, an amend) or went back to its K merges
    /// the trunk in place, so files added to the trunk since show up (I-31); any other tree
    /// switches branch, its unfinished work committed as wip on its own branch first. A K
    /// without a tree queues behind anyone already waiting; otherwise at the cap it takes the
    /// slot of a free or held idle K (O-47) or queues.
    /// Example: 4th K with GSDV_NMK_MAX_WORKTREES=3 and no idle K -> queued, true.
    pub(super) fn nmk_prepare_worktree(&mut self, index: usize, worker: &str) -> bool {
        let slot = &mut self.slots[index];
        let (workspace, view) = (&slot.data, slot.nmk.get_or_insert_default());
        let path = workspace.path.clone();
        let state = &workspace.nmk;
        // The git check (and migration) may still rebuild trees; it resumes every K when done.
        // The first workflow load names the change's repository and target branch; it resumes
        // the waiting Ks too.
        if view.awaiting_tree(worker) || !view.git_ready || !view.facts.loaded {
            return true;
        }
        let Some(change) = state.active_assignment(worker).map(str::to_owned) else {
            return false;
        };
        let plan = state.changes[&change].plan_round();
        let waiting = !view.worktree_queue.is_empty();
        if let Some(tree) = state.worktrees.get(worker) {
            // Never move a tree under a running turn; the K's idle edge retries.
            if view.live.get(worker).is_some_and(|live| live.busy) {
                return false;
            }
            if tree.change.as_deref() == Some(change.as_str()) && tree.plan == Some(plan) {
                return false;
            }
        } else if waiting || self.nmk_worktree_slots_used(index) >= nmk_worktree::max_worktrees() {
            // While anyone waits the queue is the one way to a slot: first come, first served.
            let victim = if waiting {
                None
            } else {
                self.nmk_worktree_victim(index, worker)
            };
            match victim {
                Some(victim) => self.nmk_take_slot(index, &victim, worker),
                None => {
                    let view = self.slots[index].nmk.get_or_insert_default();
                    view.worktree_queue.push_back(worker.to_owned());
                    let position = view.worktree_queue.len();
                    // The live place in the queue is read from the queue itself (its card and
                    // the overview); the header only names the wait.
                    view.statuses
                        .insert(worker.to_owned(), "Waiting for a free worktree".into());
                    nmk_journal::record(
                        &path,
                        NmkEvent::WorktreeQueued,
                        json!({"agent": worker, "position": position,
                            "cap": nmk_worktree::max_worktrees()}),
                    );
                    if waiting {
                        // A slot may have freed since the queue last moved; serve its front.
                        self.nmk_drain_worktree_queue(index);
                    }
                    return true;
                }
            }
        }
        self.nmk_spawn_worktree(index, worker);
        true
    }

    /// The K's next tree operation: its active change's lane (resolved again at a new plan,
    /// design 2.4), branch and plan. Err when the change has no lane yet (a block reason).
    /// Example: c4 returned (plan 1) -> (svc/a · main, nmk/c4, merge the target branch).
    fn nmk_tree_switch(
        &mut self,
        index: usize,
        worker: &str,
    ) -> Option<Result<(Switch, LaneKey), String>> {
        let state = &self.slots[index].data.nmk;
        let change_id = state.active_assignment(worker)?.to_owned();
        let change = &state.changes[&change_id];
        let plan = change.plan_round();
        let base = change.base.clone();
        let fresh = base.is_none();
        let held_plan = state
            .worktrees
            .get(worker)
            .filter(|tree| tree.change.as_deref() == Some(change_id.as_str()))
            .and_then(|tree| tree.plan);
        let node = self.nmk_requirement(index, change.target()).cloned();
        // The tree moving to a newer plan resolves the target again (a changed `目标分支：`
        // applies from the next plan); otherwise the change keeps the lane it was cut from.
        let new_plan = held_plan.is_some_and(|held| held < plan);
        let lane = match (&base, new_plan, &node) {
            (Some(base), false, _) => Ok(base.clone()),
            (_, _, Some(node)) => self.nmk_node_lane(index, node),
            (Some(base), true, None) => Ok(base.clone()),
            (None, _, None) => Err(format!(
                "gsdv cannot find the requirement of {change_id} in the workflow"
            )),
        };
        let lane = match lane {
            Ok(lane) => lane,
            Err(reason) => return Some(Err(reason)),
        };
        let branch = self.nmk_assign_branch(index, &change_id, worker)?;
        let step = node
            .as_ref()
            .map(|node| node.id.rsplit('-').next().unwrap_or_default().to_owned())
            .unwrap_or_default();
        let fallbacks = vec![
            format!("{branch}-{step}"),
            format!("{}{change_id}", nmk_branch::BRANCH_PREFIX),
        ]
        .into_iter()
        .filter(|name| name != &branch && nmk_branch::valid_ref(name))
        .collect();
        Some(Ok((
            Switch {
                plan,
                change: change_id,
                branch,
                // Only branches that existed before merge; a new one starts at the target head.
                merge_trunk: true,
                fresh,
                fallbacks,
                repo: lane.repo.clone(),
            },
            lane,
        )))
    }

    /// Branch of a K on a change, assigned on first use (2.9): `nmk/<line>-<intent>` when the
    /// step has an intent, `-<step>` when another in-flight change of the repository holds that
    /// name, else `nmk/<change>`; a further K of an older multi-K change gets `nmk/<change>-<k>`.
    /// Example: c91 on release/3.2 with intent upload-retry -> "nmk/3.2-upload-retry".
    pub(super) fn nmk_assign_branch(
        &mut self,
        index: usize,
        change_id: &str,
        worker: &str,
    ) -> Option<String> {
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id)?;
        if let Some(branch) = change.branches.get(worker) {
            return Some(branch.clone());
        }
        let name = if !change.branches.is_empty() {
            nmk_branch::legacy_name(change_id, worker, true)
        } else {
            let node = self.nmk_requirement(index, change.target());
            let lane = node.and_then(|node| self.nmk_node_lane(index, node).ok());
            match (node, lane) {
                (Some(node), Some(lane)) => {
                    let facts = self.nmk_facts(index);
                    let intent = facts
                        .graph
                        .find(&node.spec_id)
                        .and_then(|at| facts.graph.intent(at))
                        .map(str::to_owned);
                    let step = node.id.rsplit('-').next().unwrap_or_default();
                    let taken = self.nmk_repo_branches(index, &node.repo, change_id);
                    nmk_branch::name(intent.as_deref(), &lane.branch, step, change_id, &taken)
                }
                _ => nmk_branch::name(None, "", "", change_id, &[]),
            }
        };
        let state = &mut self.slots[index].data.nmk;
        state
            .changes
            .get_mut(change_id)?
            .branches
            .insert(worker.to_owned(), name.clone());
        Some(name)
    }

    /// Branches of the other in-flight changes in one repository, e.g. svc/a -> ["nmk/main-x"].
    fn nmk_repo_branches(&self, index: usize, repo: &Path, except: &str) -> Vec<String> {
        let state = &self.slots[index].data.nmk;
        state
            .changes
            .iter()
            .filter(|(id, change)| {
                id.as_str() != except && (!change.accepted() || state.landing(id))
            })
            .filter(|(_, change)| {
                let repo_of = change
                    .base
                    .as_ref()
                    .map(|base| base.repo.clone())
                    .or_else(|| {
                        self.nmk_requirement(index, change.target())
                            .map(|node| node.repo.clone())
                    });
                repo_of.as_deref() == Some(repo)
            })
            .flat_map(|(_, change)| change.branches.values().cloned())
            .collect()
    }

    /// Worktrees that exist or are being created, e.g. 2 installed + 1 preparing -> 3.
    fn nmk_worktree_slots_used(&self, index: usize) -> usize {
        let workspace = &self.slots[index].data;
        let pending = self
            .nmk_view(&workspace.path)
            .map(|view| {
                view.worktree_pending
                    .iter()
                    .filter(|id| !workspace.nmk.worktrees.contains_key(*id))
                    .count()
            })
            .unwrap_or(0);
        workspace.nmk.worktrees.len() + pending
    }

    /// An installed tree another K may take. Its K is either free (no open or queued work, no
    /// result that M or N is still ruling on: a return reuses the tree in place) or held (every
    /// open assignment waits on a hold, O-47: its work is kept as wip on its branch and the tree
    /// is rebuilt once it is released). A held K also must not be about to start a turn: no
    /// mail waiting, no batch in flight or under its turn check, no digest handed over since it
    /// went idle (the next tick looks again). A running K must have idled for at least
    /// `GSDV_NMK_EVICT_IDLE_SECS`. Free Ks go first, then Ks that are not running, then the one
    /// idle longest.
    /// Example: k2 accepted and idle 5 min, k3 awaiting review -> k2; only k1 and k5 held
    /// (`depend`), k1 idle longer -> k1.
    fn nmk_worktree_victim(&self, index: usize, worker: &str) -> Option<String> {
        let state = &self.slots[index].data.nmk;
        let view = self.nmk_view(&self.slots[index].data.path);
        let min_idle = evict_idle();
        state
            .worktrees
            .keys()
            .filter(|id| {
                *id != worker && view.is_none_or(|view| !view.worktree_pending.contains(*id))
            })
            .filter_map(|id| {
                let free = nmk_scheduler::worker_free(state, id)
                    && !nmk_scheduler::awaiting_verdict(state, id);
                if !free && !nmk_scheduler::worker_held(state, id) {
                    return None;
                }
                // Not running: nothing to interrupt (Duration::MAX). Otherwise its idle time.
                let idle = match view.and_then(|view| view.live.get(id)) {
                    None => Duration::MAX,
                    Some(live) if live.busy => return None,
                    Some(live) => {
                        let since = view.and_then(|view| view.idle_since.get(id))?;
                        let mailbox = view.and_then(|view| view.mailboxes.get(id));
                        let turn_ahead = mailbox.is_some_and(|mailbox| {
                            mailbox.has_pending() || mailbox.in_flight || mailbox.checking
                        }) || live.delivered_at.is_some_and(|at| at >= *since);
                        if !free && turn_ahead {
                            return None;
                        }
                        let idle = since.elapsed();
                        if idle < min_idle {
                            return None;
                        }
                        idle
                    }
                };
                Some(((free, idle), id))
            })
            .max_by_key(|(key, _)| *key)
            .map(|(_, id)| id.clone())
    }

    /// Free `victim`'s slot for `worker`: a held K yields its tree (O-47, journaled as
    /// `worktree_yield`; it is neither parked nor emptied), a free K is evicted as before.
    /// Example: k1 waiting for c20, k4 needs a slot -> {"agent":"k1","change":"c21","for":"k4"}.
    fn nmk_take_slot(&mut self, index: usize, victim: &str, worker: &str) {
        let state = &self.slots[index].data.nmk;
        if let Some(holds) = nmk_scheduler::worker_holds(state, victim) {
            nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::WorktreeYield,
                json!({"agent": victim, "change": state.active_assignment(victim),
                    "waits": nmk_scheduler::hold_subject(&holds), "for": worker}),
            );
        }
        self.nmk_remove_worktree(index, victim);
    }

    /// Create or switch `worker`'s tree onto its change's branch in the background, in the
    /// change's repository (a tree of another repository goes first, its work kept as wip on
    /// its branch); the target branch is made local from `origin/<b>` when needed; the K starts
    /// when it is ready. A change without a lane gets a block item on the K's work.
    /// Example: k2 moves from delivered c4 (api) to c6 (web) -> api tree removed, web tree made.
    fn nmk_spawn_worktree(&mut self, index: usize, worker: &str) {
        let path = self.slots[index].data.path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let (switch, lane) = match self.nmk_tree_switch(index, worker) {
            None => return,
            Some(Ok(found)) => found,
            Some(Err(reason)) => {
                if let Some(change) = self.slots[index]
                    .data
                    .nmk
                    .active_assignment(worker)
                    .map(str::to_owned)
                {
                    let action = BlockedAction::Work {
                        agent: worker.to_owned(),
                    };
                    self.nmk_hold(index, &change, action, &reason);
                }
                return;
            }
        };
        let old_repo = self.slots[index]
            .data
            .nmk
            .worktrees
            .get(worker)
            .map(|tree| tree.repo.clone())
            .filter(|repo| repo != &lane.repo)
            .map(|repo| self.nmk_repo_path(index, &repo));
        let repo = self.nmk_repo_path(index, &lane.repo);
        self.mark_workspace_store_dirty();
        let view = self.slots[index].nmk.get_or_insert_default();
        view.worktree_pending.insert(worker.to_owned());
        view.statuses
            .insert(worker.to_owned(), "Preparing worktree…".into());
        nmk_journal::record(
            &path,
            NmkEvent::WorktreePrepare,
            json!({"agent": worker, "change": switch.change, "plan": switch.plan,
                "branch": switch.branch, "lane": lane.to_string()}),
        );
        let tx = self.app_event_tx.clone();
        let worker = worker.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let result: WorktreeReady = async {
                if let Some(old) = &old_repo {
                    // The tree belongs to another repository: keep its work, then drop it.
                    nmk_worktree::remove(old, &dir, &worker)
                        .await
                        .map_err(|error| TreeFailed::Error(format!("{error:#}")))?;
                }
                nmk_target::ensure_local(&repo, &lane.branch)
                    .await
                    .map_err(|error| TreeFailed::Blocked(format!("{}: {error}", lane)))?;
                let (tree, markers, branch) =
                    nmk_branch::switch(&repo, &dir, &worker, &lane.branch, &switch)
                        .await
                        .map_err(|error| {
                            let text = format!("{error:#}");
                            if text.contains("is not an NMK branch")
                                || text.contains("external worktree")
                            {
                                TreeFailed::Blocked(text)
                            } else {
                                TreeFailed::Error(text)
                            }
                        })?;
                Ok(Prepared {
                    tree,
                    markers,
                    branch,
                    lane,
                })
            }
            .await;
            (tx)(RuntimeEvent::WorktreeReady(path, worker, result));
        });
    }

    /// Start queued Ks in order while slots are free, evicting idle Ks' trees when needed.
    /// Example: k3 delivered (free) and k4 queued -> k3's tree removed, k4's prepared.
    pub(super) fn nmk_drain_worktree_queue(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        if self.slots[index].data.nmk.environment_pause.is_some() {
            // Paused Ks may not start; the queue resumes with the workspace.
            return;
        }
        loop {
            let Some(worker) = self
                .nmk_view(&path)
                .and_then(|view| view.worktree_queue.front().cloned())
            else {
                return;
            };
            let state = &self.slots[index].data.nmk;
            // A K held while it queued leaves the queue: its release queues it again (O-47),
            // so it never takes a slot only to give it up.
            let wanted = state.workers.get(&worker).is_some_and(|k| !k.parked)
                && !state.unhealthy.contains_key(&worker)
                && state.active_assignment(&worker).is_some()
                && !nmk_scheduler::worker_held(state, &worker);
            if wanted && self.nmk_worktree_slots_used(index) >= nmk_worktree::max_worktrees() {
                let Some(victim) = self.nmk_worktree_victim(index, &worker) else {
                    return;
                };
                self.nmk_take_slot(index, &victim, &worker);
            }
            let view = self.slots[index].nmk.get_or_insert_default();
            view.worktree_queue.pop_front();
            view.statuses.remove(&worker);
            if wanted {
                self.nmk_spawn_worktree(index, &worker);
            }
        }
    }

    /// Install a prepared worktree and start or restart the K in it.
    /// Example: k2 created on nmk/c4 -> started in worktrees/k2 with its session.
    pub(super) fn nmk_worktree_ready(&mut self, path: &Path, worker: &str, result: WorktreeReady) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let view = self.slots[index].nmk.get_or_insert_default();
        view.worktree_pending.remove(worker);
        view.statuses.remove(worker);
        let mut conflicted = None;
        match result {
            Ok(Prepared {
                tree,
                markers,
                branch,
                lane,
            }) => {
                // The lane and the branch the tree really got are the change's from now on.
                if let Some(change) = tree
                    .change
                    .as_ref()
                    .and_then(|change| self.slots[index].data.nmk.changes.get_mut(change))
                {
                    change.base = Some(lane.clone());
                    change.branches.insert(worker.to_owned(), branch.clone());
                }
                nmk_journal::record(
                    path,
                    NmkEvent::WorktreeReady,
                    json!({"agent": worker, "change": tree.change, "plan": tree.plan,
                        "branch": branch, "lane": lane.to_string(),
                        "markers": markers}),
                );
                if !markers.is_empty()
                    && let Some(change) = tree.change.clone()
                {
                    conflicted = Some((
                        change,
                        tree.plan.unwrap_or_default(),
                        markers,
                        lane.branch.clone(),
                    ));
                }
                let state = &mut self.slots[index].data.nmk;
                let moved = state
                    .worktrees
                    .get(worker)
                    .is_none_or(|old| old.cwd != tree.cwd || old.repo != tree.repo);
                state.worktrees.insert(worker.to_owned(), tree);
                self.mark_workspace_store_dirty();
                if moved && self.nmk_host_running(index, worker) {
                    // The process cwd is fixed at launch; resume the same session in the new tree.
                    self.stop_nmk_node(index, worker);
                }
            }
            Err(TreeFailed::Blocked(reason)) => {
                nmk_journal::record(
                    path,
                    NmkEvent::WorktreeFailed,
                    json!({"agent": worker, "error": reason, "blocked": true}),
                );
                if let Some(change) = self.slots[index]
                    .data
                    .nmk
                    .active_assignment(worker)
                    .map(str::to_owned)
                {
                    let action = BlockedAction::Work {
                        agent: worker.to_owned(),
                    };
                    self.nmk_hold(index, &change, action, &reason);
                }
                self.nmk_drain_worktree_queue(index);
                return;
            }
            Err(TreeFailed::Error(error)) => {
                nmk_journal::record(
                    path,
                    NmkEvent::WorktreeFailed,
                    json!({"agent": worker, "error": error}),
                );
                log::warn!("NMK worktree for {worker} failed: {error}");
                self.pause_nmk_for_delivery_failure(path, worker, &error);
                self.push_toast(format!("{worker} worktree: {error}"), ToastLevel::Error);
            }
        }
        let has_mail = self
            .nmk_view(path)
            .and_then(|view| view.mailboxes.get(worker))
            .is_some_and(|mailbox| mailbox.has_pending());
        // A K resumed after a restart has no mail yet; its open work is reason enough.
        let has_work = self.slots[index]
            .data
            .nmk
            .active_assignment(worker)
            .is_some();
        if (has_mail || has_work)
            && !self.nmk_host_running(index, worker)
            && let Err(error) = self.start_nmk_node(index, worker)
        {
            self.push_toast(format!("{worker}: {error}"), ToastLevel::Error);
        }
        // After the start: a resumed K first gets its recovery summary, then these notes.
        if let Some((change, plan, markers, trunk)) = conflicted {
            let text = format!(
                "gsdv merged the trunk into your branch for {change} plan {plan}; conflict markers are left in: {}. Resolve them, commit the merge and keep your change.{}",
                markers.join(", "),
                crate::nmk_branch::spec_conflict_note(&trunk, &markers)
            );
            self.nmk_notify(
                index,
                worker,
                None,
                MailEntry::new(Some((&change, plan)), text),
            );
        }
        self.nmk_schedule_flush(path, worker);
        self.nmk_drain_worktree_queue(index);
    }

    /// Release a worker's worktree and TMPDIR in the background, e.g. parking k4
    /// or evicting idle k2 for a queued K. A K still running there is stopped with everything
    /// it started, since its working directory is about to disappear. Its unfinished work is
    /// committed as wip on the change's branch first.
    pub(super) fn nmk_remove_worktree(&mut self, index: usize, worker: &str) {
        let path = self.slots[index].data.path.clone();
        if self.nmk_host_running(index, worker) {
            self.stop_nmk_node(index, worker);
            self.nmk_reap(index, Some(worker));
        }
        let removed = self.slots[index].data.nmk.worktrees.remove(worker);
        if removed.is_some() {
            self.mark_workspace_store_dirty();
        }
        let repo = removed
            .as_ref()
            .map(|tree| self.nmk_repo_path(index, &tree.repo));
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        nmk_journal::record(&path, NmkEvent::WorktreeRemoved, json!({"agent": worker}));
        let worker = worker.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            if let Some(repo) = repo {
                // G4=b: a wip commit that failed keeps the folder (its next switch reuses it).
                if let Err(error) = nmk_worktree::remove(&repo, &dir, &worker).await {
                    nmk_journal::record(
                        &path,
                        NmkEvent::WorktreeFailed,
                        json!({"agent": worker, "error": format!("{error:#}"), "kept": true}),
                    );
                }
            } else {
                // A K without a tree still owns its TMPDIR.
                let _ = tokio::fs::remove_dir_all(nmk_worktree::tmp_dir(&dir, &worker)).await;
            }
        });
    }

    /// Stop every process an agent (or, with `None`, the whole workspace) started, including
    /// detached ones, except the live generations. Example: pause -> k10's nohup'ed ruby killed.
    pub(super) fn nmk_reap(&mut self, index: usize, agent: Option<&str>) {
        let path = self.slots[index].data.path.clone();
        let prefixes = vec![match agent {
            Some(agent) => nmk_procs::agent_prefix(&path, agent),
            None => nmk_procs::workspace_prefix(&path),
        }];
        let keep: Vec<String> = self
            .nmk_view(&path)
            .map(|view| {
                view.live
                    .iter()
                    .map(|(id, live)| nmk_procs::marker(&path, id, live.generation))
                    .collect()
            })
            .unwrap_or_default();
        let scope = agent.unwrap_or("*").to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let stopped = nmk_procs::stop_marked(prefixes, keep).await;
            if stopped.is_empty() {
                return;
            }
            log::info!(
                "NMK stopped {} leftover processes of {scope}",
                stopped.len()
            );
            let processes: Vec<String> = stopped
                .iter()
                .map(|(pid, name)| format!("{pid} {name}"))
                .collect();
            nmk_journal::record(
                &path,
                NmkEvent::Reaped,
                json!({"agent": scope, "processes": processes}),
            );
        });
    }
}
