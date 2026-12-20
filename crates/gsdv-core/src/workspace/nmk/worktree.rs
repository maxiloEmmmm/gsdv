//! Worker worktrees, driven from the UI drain: one active change per tree (its branch, in the
//! change's repository, G10=a: a K follows its change into any repository), the cap and its
//! queue, installation, removal and the processes left behind.
//!
//! Git runs on the background runtime; the drain only records outcomes.
use super::worktree_yield::Victim;
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_branch::Switch;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{LaneKey, NmkRole, NmkWorktree};
use crate::nmk_priority::Priority;
use crate::nmk_worktree::TreeProblem;
use crate::{nmk_branch, nmk_journal, nmk_procs, nmk_scheduler, nmk_target, nmk_worktree};
use serde_json::json;

/// A prepared tree: the tree, files with conflict markers, the branch used, its lane and the
/// build state a new tree was seeded with.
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
    /// What a newly created tree got from the shared checkout; None for a tree reused in place.
    seed: Option<crate::nmk_seed::Seeded>,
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
    /// slot of a free, held or idle K (O-47, `nmk_worktree_victim`) or queues.
    /// Example: 4th K with GSDV_NMK_MAX_WORKTREES=3 and no idle K -> queued, true.
    pub(super) fn nmk_prepare_worktree(&mut self, index: usize, worker: &str) -> bool {
        let slot = &mut self.slots[index];
        let (workspace, view) = (&slot.data, slot.nmk.get_or_insert_default());
        let path = workspace.path.clone();
        let state = &workspace.nmk;
        // Trees wait for the git check; it resumes every K when done.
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
                // The ledger names the right tree; it is used only once it passed the check.
                if view.trees_checked.contains(worker) {
                    return false;
                }
                self.nmk_check_tree(index, worker);
                return true;
            }
        } else if waiting || !self.nmk_worktree_room(index) {
            // While anyone waits the queue is the one way to a slot, most urgent change first.
            let victim = if waiting {
                Victim::None
            } else {
                self.nmk_worktree_victim(index, worker)
            };
            match victim {
                Victim::Take(victim) => self.nmk_yield_worktree(index, &victim, worker),
                Victim::None => {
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
        // The tree moving to a newer plan resolves the target again (a target branch changed in gsdv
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
            nmk_branch::further_worker_name(change_id, worker)
        } else {
            let node = self.nmk_requirement(index, change.target());
            let lane = node.and_then(|node| self.nmk_node_lane(index, node).ok());
            match (node, lane) {
                (Some(node), Some(lane)) => {
                    // The intent the change was routed by (its M's line); an older change
                    // without one reads its node's.
                    let intent = change.intent.clone().or_else(|| {
                        let facts = self.nmk_facts(index);
                        facts
                            .graph
                            .find(&node.spec_id)
                            .and_then(|at| facts.graph.intent(at))
                            .map(str::to_owned)
                    });
                    let step = node.id.rsplit('-').next().unwrap_or_default();
                    let taken: Vec<String> = self
                        .nmk_repo_branches(index, &node.repo)
                        .into_iter()
                        .filter(|(change, _, _)| *change != change_id)
                        .map(|(_, _, branch)| branch.to_owned())
                        .collect();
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

    /// Whether one more worktree fits: always, unless the user set a cap
    /// (`GSDV_NMK_MAX_WORKTREES`) and it is reached. Example: no cap -> true; cap 3, 3 used -> false.
    pub(super) fn nmk_worktree_room(&self, index: usize) -> bool {
        nmk_worktree::max_worktrees().is_none_or(|cap| self.nmk_worktree_slots_used(index) < cap)
    }

    /// Whether a new K for a change of priority `rank` would get a worktree now: no queued K
    /// with started work of at least that rank is ahead of it, and there is room or a K may give
    /// its tree up (O-47). Example: room, nobody queued -> true; full, every K busy -> false.
    pub(super) fn nmk_tree_available(&self, index: usize, rank: Priority) -> bool {
        let ahead = self
            .nmk_worktree_queue_next(index)
            .is_some_and(|(_, queued)| queued >= rank);
        !ahead
            && (self.nmk_worktree_room(index)
                || matches!(self.nmk_worktree_victim(index, ""), Victim::Take(_)))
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
                let fresh = !dir.join("worktrees").join(&worker).join(".git").exists();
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
                // A new tree gets the shared checkout's build state before the K builds in it.
                let seed = match fresh {
                    true => Some(crate::nmk_seed::seed(&repo, &tree.path).await),
                    false => None,
                };
                Ok(Prepared {
                    tree,
                    markers,
                    branch,
                    lane,
                    seed,
                })
            }
            .await;
            (tx)(RuntimeEvent::WorktreeReady(path, worker, result));
        });
    }

    /// The queued K whose active change is most urgent (gsdv's priority); ties keep queue order.
    /// Example: [k4 on c8, k5 on c3 that c9 waits on] -> k5.
    /// The queued K whose active change is most urgent, with that change's priority.
    pub(super) fn nmk_worktree_queue_next(&self, index: usize) -> Option<(String, Priority)> {
        let queue = &self.nmk_view(&self.slots[index].data.path)?.worktree_queue;
        if queue.is_empty() {
            return None;
        }
        let ranks = self.nmk_priorities(index);
        let state = &self.slots[index].data.nmk;
        let rank = |worker: &str| {
            state
                .active_assignment(worker)
                .and_then(|change| ranks.get(change))
                .copied()
                .unwrap_or_default()
        };
        queue
            .iter()
            .enumerate()
            .max_by_key(|(at, worker)| (rank(worker), std::cmp::Reverse(*at)))
            .map(|(_, worker)| (worker.clone(), rank(worker)))
    }

    /// Start queued Ks, most urgent change first, while slots are free, taking idle Ks' trees
    /// when needed. Example: k3 delivered (free) and k4 queued -> k3's tree removed, k4's prepared.
    pub(super) fn nmk_drain_worktree_queue(&mut self, index: usize) {
        self.nmk_serve_worktree_queue(index, None);
    }

    /// Like [`Self::nmk_drain_worktree_queue`], but only Ks whose change ranks at least `floor`
    /// (the most urgent dispatch still waiting for a K): started work goes first unless a
    /// waiting dispatch outranks it. Example: floor = c4 (9 changes wait on it), k2 queued on c2
    /// (nobody waits) -> k2 keeps waiting.
    pub(super) fn nmk_serve_worktree_queue(&mut self, index: usize, floor: Option<Priority>) {
        if self.slots[index].data.nmk.environment_pause.is_some() {
            // Paused Ks may not start; the queue resumes with the workspace.
            return;
        }
        loop {
            let Some((worker, rank)) = self.nmk_worktree_queue_next(index) else {
                return;
            };
            if floor.is_some_and(|floor| rank < floor) {
                return;
            }
            let state = &self.slots[index].data.nmk;
            // A K held while it queued leaves the queue: its release queues it again (O-47),
            // so it never takes a slot only to give it up.
            let wanted = state.workers.get(&worker).is_some_and(|k| !k.parked)
                && !state.unhealthy.contains_key(&worker)
                && state.active_assignment(&worker).is_some()
                && !nmk_scheduler::worker_held(state, &worker);
            if wanted && !self.nmk_worktree_room(index) {
                match self.nmk_worktree_victim(index, &worker) {
                    Victim::Take(victim) => self.nmk_yield_worktree(index, &victim, &worker),
                    Victim::None => return,
                }
            }
            let view = self.slots[index].nmk.get_or_insert_default();
            view.worktree_queue.retain(|queued| *queued != worker);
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
        // (change, plan, branch, target) of a tree that went in, for the rebuild note.
        let installed;
        match result {
            Ok(Prepared {
                tree,
                markers,
                branch,
                lane,
                seed,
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
                        "markers": markers, "seed": seed}),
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
                installed = Some((
                    tree.change.clone().unwrap_or_default(),
                    tree.plan.unwrap_or_default(),
                    branch,
                    lane.branch,
                ));
                let state = &mut self.slots[index].data.nmk;
                let moved = state
                    .worktrees
                    .get(worker)
                    .is_none_or(|old| old.cwd != tree.cwd || old.repo != tree.repo);
                state.worktrees.insert(worker.to_owned(), tree);
                // Built just now on its branch: as good as a passed check.
                self.slots[index]
                    .nmk
                    .get_or_insert_default()
                    .trees_checked
                    .insert(worker.to_owned());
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
                // Starting the K now would ask for the same tree again at once (a hot loop):
                // its change is held with the error, and its N continues it once it is fixed.
                if let Some(change) = self.slots[index]
                    .data
                    .nmk
                    .active_assignment(worker)
                    .map(str::to_owned)
                {
                    let action = BlockedAction::Work {
                        agent: worker.to_owned(),
                    };
                    self.nmk_hold(index, &change, action, &format!("worktree: {error}"));
                }
                self.nmk_drain_worktree_queue(index);
                return;
            }
        }
        // A K removed while its tree was prepared (「全部新会话」): the tree goes again at once.
        if NmkRole::of(worker) == Some(NmkRole::K)
            && !self.slots[index].data.nmk.workers.contains_key(worker)
        {
            self.nmk_remove_worktree(index, worker);
            self.nmk_drain_worktree_queue(index);
            return;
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
        // Before the test-machine lease gate passes the K waits; the gate starts it.
        let gated = !self.slots[index].data.nmk.lease_gate.passed();
        if (has_mail || has_work)
            && !gated
            && !self.nmk_host_running(index, worker)
            && let Err(error) = self.start_nmk_node(index, worker)
        {
            self.push_toast(format!("{worker}: {error}"), ToastLevel::Error);
        }
        // After the start: a resumed K first gets its recovery summary, then these notes.
        if let Some((change, plan, branch, target)) = installed {
            self.nmk_note_rebuilt(index, worker, (&change, plan), &branch, &target);
        }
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
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .trees_checked
            .remove(worker);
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

    /// Drop a ledger tree entry that failed [`nmk_worktree::check`]: its slot is free, a K still
    /// running there is stopped, the folder (if any) stays for the next switch to reuse or
    /// rebuild, a breaker trip the missing folder caused is cleared, and a K with open work is
    /// told and put back in line for a fresh tree from its branch, the normal way.
    /// Example: k3's folder deleted by hand -> journal `worktree_gone`, k3's "delivery failed 3
    /// times: … No such file or directory" trip cleared, k3 told and queued for a tree on nmk/c3.
    pub(super) fn nmk_forget_worktree(
        &mut self,
        index: usize,
        worker: &str,
        problem: &TreeProblem,
    ) {
        let path = self.slots[index].data.path.clone();
        if self.nmk_host_running(index, worker) {
            self.stop_nmk_node(index, worker);
            self.nmk_reap(index, Some(worker));
        }
        let Some(tree) = self.slots[index].data.nmk.worktrees.remove(worker) else {
            return;
        };
        self.mark_workspace_store_dirty();
        let view = self.slots[index].nmk.get_or_insert_default();
        view.trees_checked.remove(worker);
        // Deliveries failed because of the folder, not the K: they no longer count.
        if let Some(mailbox) = view.mailboxes.get_mut(worker) {
            mailbox.failures = 0;
        }
        let missing = matches!(problem, TreeProblem::Missing(_));
        let cleared = missing && self.nmk_clear_missing_dir_trip(index, worker);
        nmk_journal::record(
            &path,
            NmkEvent::WorktreeGone,
            json!({"agent": worker, "path": tree.path, "change": tree.change,
                "reason": problem.reason(), "missing": missing, "breaker_cleared": cleared}),
        );
        let state = &self.slots[index].data.nmk;
        if let Some(change_id) = state.active_assignment(worker).map(str::to_owned) {
            let change = &state.changes[&change_id];
            let plan = change.plan_round();
            let branch = change.branches.get(worker).cloned().unwrap_or_default();
            let note = format!(
                "Your worktree {} is gone ({}). gsdv builds you a fresh one from your branch `{branch}`: your commits (and any `wip (gsdv)` commit) are on it; files never committed in the old folder are lost.",
                tree.path.display(),
                problem.reason()
            );
            // Each loss is news, even in the same words as an earlier one.
            let entry = MailEntry {
                dedupe: false,
                ..MailEntry::new(Some((&change_id, plan)), note)
            };
            self.nmk_notify(index, worker, None, entry);
            self.nmk_reclaim_worktree(index, worker);
        }
        self.nmk_drain_worktree_queue(index);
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
